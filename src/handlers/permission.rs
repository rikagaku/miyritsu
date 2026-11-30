use std::collections::HashMap;

use serde::Deserialize;

use crate::handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin};

/// `permissions.json` root: guild id -> guild config.
pub type PermissionsFile = HashMap<String, GuildConfig>;

/// A guild entry from `permissions.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct GuildConfig {
    #[allow(dead_code)] // kept for parity with permissions.json
    pub name: String,
    pub commands: HashMap<String, CommandConfig>,
}

/// Per-command permission config.
#[derive(Debug, Clone, Deserialize)]
pub struct CommandConfig {
    pub roles: CommandRoles,
}

/// Roles allowed to run a command.
#[derive(Debug, Clone, Deserialize)]
pub struct CommandRoles {
    /// `"public"`, `"private"`, or a list of role ids.
    #[serde(default = "default_allowed")]
    pub allowed: Allowed,
    /// Minimum role/permission viewer. `"public"` or `"private"` by default.
    #[serde(default = "default_min_viewer", rename = "minViewer")]
    pub min_viewer: Allowed,
}

/// Either a keyword or an explicit role list.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Allowed {
    Keyword(Keyword),
    Roles(Vec<String>),
}

/// `public` or `private`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Keyword {
    Public,
    Private,
}

fn default_allowed() -> Allowed {
    Allowed::Keyword(Keyword::Private)
}

fn default_min_viewer() -> Allowed {
    Allowed::Keyword(Keyword::Private)
}

impl Default for CommandRoles {
    fn default() -> Self {
        Self {
            allowed: default_allowed(),
            min_viewer: default_min_viewer(),
        }
    }
}

/// Loads `permissions.json` and answers authorization questions.
pub struct PermissionsHandler {
    file: PermissionsFile,
}

impl PermissionsHandler {
    /// Parse `permissions.json` content.
    pub fn from_json(json: &str) -> Result<Self, BotErr> {
        let file: PermissionsFile = serde_json::from_str(json).map_err(|e| {
            BotError::new(
                format!("invalid permissions.json: {e}"),
                ErrorKind::CorruptedFile,
                ErrorOrigin::Internal,
            )
        })?;
        Ok(Self { file })
    }

    /// Load and parse `permissions.json` from a path.
    pub fn load_from(path: &str) -> Result<Self, BotErr> {
        let raw = std::fs::read_to_string(path)?;
        Self::from_json(&raw)
    }

    fn command_config(&self, guild_id: &str, command_name: &str) -> Option<&CommandRoles> {
        self.file
            .get(guild_id)
            .and_then(|guild| guild.commands.get(command_name))
            .map(|cmd| &cmd.roles)
    }

    /// Whether a member with `member_role_ids` may use `command_name`.
    ///
    /// Rules, in order:
    /// 1. `private` (default) → only administrators.
    /// 2. `public` → everyone.
    /// 3. a list of role ids → any of those roles, plus administrators.
    pub fn is_allowed(
        &self,
        guild_id: &str,
        command_name: &str,
        member_role_ids: &[String],
        is_administrator: bool,
    ) -> bool {
        if is_administrator {
            return true;
        }

        match self.command_config(guild_id, command_name) {
            None => false,
            Some(roles) => match &roles.allowed {
                Allowed::Keyword(Keyword::Public) => true,
                Allowed::Keyword(Keyword::Private) => false,
                Allowed::Roles(allowed) => member_role_ids
                    .iter()
                    .any(|role| allowed.iter().any(|a| a == role)),
            },
        }
    }

    /// Serialize `allowed` into the storage representation used by the DB.
    pub fn allowed_to_storage(roles: &Option<CommandRoles>) -> String {
        match roles.as_ref().map(|r| &r.allowed) {
            Some(Allowed::Keyword(Keyword::Public)) => "public".to_string(),
            Some(Allowed::Keyword(Keyword::Private)) | None => "private".to_string(),
            Some(Allowed::Roles(list)) => list.join(","),
        }
    }

    /// Snapshot of `(guild_id, command names)` for boot-time sync.
    ///
    /// Returns owned data so callers never hold a lock across an await.
    pub fn entries(&self) -> Vec<(String, Vec<String>)> {
        self.file
            .iter()
            .map(|(guild_id, guild)| (guild_id.clone(), guild.commands.keys().cloned().collect()))
            .collect()
    }

    /// Apply an `allowed` change to the in-memory table so it takes effect
    /// immediately, without a restart.
    ///
    /// Accepts the storage form: `public`, `private`, or comma-separated role ids.
    pub fn set_allowed(
        &mut self,
        guild_id: &str,
        command_name: &str,
        allowed: &str,
    ) -> Result<(), BotErr> {
        let parsed = parse_stored_allowed(allowed)?;

        let guild = self
            .file
            .entry(guild_id.to_string())
            .or_insert(GuildConfig {
                name: String::new(),
                commands: HashMap::new(),
            });

        guild
            .commands
            .entry(command_name.to_string())
            .or_insert_with(|| CommandConfig {
                roles: CommandRoles::default(),
            })
            .roles
            .allowed = parsed;

        Ok(())
    }
}

/// Parse the storage representation back into an `Allowed` value.
pub fn parse_stored_allowed(value: &str) -> Result<Allowed, BotErr> {
    match value {
        "public" => Ok(Allowed::Keyword(Keyword::Public)),
        "private" => Ok(Allowed::Keyword(Keyword::Private)),
        roles => {
            let list: Vec<String> = roles
                .split(',')
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .map(str::to_string)
                .collect();

            if list.is_empty() {
                return Err(BotError::new(
                    "empty allowed value",
                    ErrorKind::InvalidValue,
                    ErrorOrigin::User,
                ));
            }

            Ok(Allowed::Roles(list))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handler() -> PermissionsHandler {
        PermissionsHandler::from_json(
            r#"{
                "111": {
                    "name": "Test",
                    "commands": {
                        "public_cmd": { "roles": { "allowed": "public" } },
                        "private_cmd": { "roles": { "allowed": "private" } },
                        "role_cmd": { "roles": { "allowed": ["999"] } }
                    }
                }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn administrators_always_pass() {
        let h = handler();
        assert!(h.is_allowed("111", "private_cmd", &[], true));
    }

    #[test]
    fn public_and_private_keywords() {
        let h = handler();
        assert!(h.is_allowed("111", "public_cmd", &[], false));
        assert!(!h.is_allowed("111", "private_cmd", &[], false));
    }

    #[test]
    fn role_lists_are_honored() {
        let h = handler();
        assert!(h.is_allowed("111", "role_cmd", &["999".to_string()], false));
        assert!(!h.is_allowed("111", "role_cmd", &["123".to_string()], false));
    }

    #[test]
    fn unknown_guild_or_command_is_denied() {
        let h = handler();
        assert!(!h.is_allowed("404", "public_cmd", &[], false));
        assert!(!h.is_allowed("111", "missing", &[], false));
    }
}
