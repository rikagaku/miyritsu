use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin};

/// `permissions.json` root: guild id -> guild config.
pub type PermissionsFile = HashMap<String, GuildConfig>;

/// A guild entry from `permissions.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuildConfig {
    pub name: String,
    pub commands: HashMap<String, CommandConfig>,
}

/// Per-command permission config.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandConfig {
    pub roles: CommandRoles,
}

/// The two permission dimensions of one command.
///
/// - `allowed` (**exec**): who may *run* the command.
/// - `min_viewer` (**read**): who may *see/consult* the command.
///
/// Both follow the same policy: `"public"`, `"private"` (default) or a
/// list of role ids.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandRoles {
    /// Who may run the command: `"public"`, `"private"`, or a list of role ids.
    #[serde(default = "default_allowed")]
    pub allowed: Allowed,
    /// Who may see/consult the command: `"public"` or `"private"` by default.
    #[serde(default = "default_min_viewer", rename = "minViewer")]
    pub min_viewer: Allowed,
}

/// Either a keyword or an explicit role list.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Allowed {
    Keyword(Keyword),
    Roles(Vec<String>),
}

/// `public` or `private`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

/// What each permission dimension decides for one command.
///
/// Both are evaluated independently: a member may be allowed to *see* a
/// command (`read`) without being allowed to *run* it (`exec`), and vice
/// versa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandAccess {
    /// Whether the member may see/consult the command (`minViewer`).
    pub read: bool,
    /// Whether the member may run the command (`allowed`).
    pub exec: bool,
}

/// How a single policy (`Allowed`) is interpreted.
///
/// 1. `private` (default) → only administrators.
/// 2. `public` → everyone.
/// 3. a list of role ids → any of those roles, plus administrators.
fn policy_grants(policy: &Allowed, member_role_ids: &[String], is_administrator: bool) -> bool {
    if is_administrator {
        return true;
    }

    match policy {
        Allowed::Keyword(Keyword::Public) => true,
        Allowed::Keyword(Keyword::Private) => false,
        Allowed::Roles(allowed) => member_role_ids
            .iter()
            .any(|role| allowed.iter().any(|a| a == role)),
    }
}

/// Which policy field a setter targets.
#[derive(Debug, Clone, Copy)]
enum PolicyKind {
    Exec,
    Read,
}

/// Loads `permissions.json` and answers authorization questions.
#[derive(Clone)]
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

    /// Whether a member with `member_role_ids` may *run* `command_name`.
    ///
    /// The `exec` dimension (`allowed`); see [`Self::resolve`].
    pub fn is_allowed(
        &self,
        guild_id: &str,
        command_name: &str,
        member_role_ids: &[String],
        is_administrator: bool,
    ) -> bool {
        self.resolve(guild_id, command_name, member_role_ids, is_administrator)
            .exec
    }

    /// Whether a member with `member_role_ids` may *see* `command_name`.
    ///
    /// The `read` dimension (`minViewer`); see [`Self::resolve`].
    pub fn can_view(
        &self,
        guild_id: &str,
        command_name: &str,
        member_role_ids: &[String],
        is_administrator: bool,
    ) -> bool {
        self.resolve(guild_id, command_name, member_role_ids, is_administrator)
            .read
    }

    /// Evaluate read and exec independently for one command.
    ///
    /// An unknown guild or command grants nothing: the default policy is
    /// `private`, so members who are not administrators are denied on both
    /// dimensions.
    pub fn resolve(
        &self,
        guild_id: &str,
        command_name: &str,
        member_role_ids: &[String],
        is_administrator: bool,
    ) -> CommandAccess {
        match self.command_config(guild_id, command_name) {
            None => CommandAccess {
                read: false,
                exec: false,
            },
            Some(roles) => CommandAccess {
                read: policy_grants(&roles.min_viewer, member_role_ids, is_administrator),
                exec: policy_grants(&roles.allowed, member_role_ids, is_administrator),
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

    /// Apply an `allowed` (**exec**) change to the in-memory table so it
    /// takes effect immediately, without a restart.
    ///
    /// Accepts the storage form: `public`, `private`, or comma-separated role ids.
    pub fn set_allowed(
        &mut self,
        guild_id: &str,
        command_name: &str,
        allowed: &str,
    ) -> Result<(), BotErr> {
        self.set_policy(guild_id, command_name, allowed, PolicyKind::Exec)
    }

    /// Apply a `min_viewer` (**read**) change to the in-memory table so it
    /// takes effect immediately, without a restart.
    ///
    /// Accepts the storage form: `public`, `private`, or comma-separated role ids.
    pub fn set_min_viewer(
        &mut self,
        guild_id: &str,
        command_name: &str,
        min_viewer: &str,
    ) -> Result<(), BotErr> {
        self.set_policy(guild_id, command_name, min_viewer, PolicyKind::Read)
    }

    fn set_policy(
        &mut self,
        guild_id: &str,
        command_name: &str,
        value: &str,
        kind: PolicyKind,
    ) -> Result<(), BotErr> {
        let parsed = parse_stored_allowed(value)?;

        let guild = self
            .file
            .entry(guild_id.to_string())
            .or_insert(GuildConfig {
                name: String::new(),
                commands: HashMap::new(),
            });

        let roles = &mut guild
            .commands
            .entry(command_name.to_string())
            .or_insert_with(|| CommandConfig {
                roles: CommandRoles::default(),
            })
            .roles;

        match kind {
            PolicyKind::Exec => roles.allowed = parsed,
            PolicyKind::Read => roles.min_viewer = parsed,
        }

        Ok(())
    }

    /// Serialize the whole table back into `permissions.json` format.
    ///
    /// Round-trip safe: loading the result again yields the same table,
    /// including `minViewer` values.
    pub fn to_json(&self) -> Result<String, BotErr> {
        serde_json::to_string_pretty(&self.file).map_err(|e| {
            BotError::new(
                format!("failed to serialize permissions.json: {e}"),
                ErrorKind::CorruptedFile,
                ErrorOrigin::Internal,
            )
        })
    }

    /// Write the table to `path` atomically.
    ///
    /// The content is written to a sibling temporary file first and then
    /// renamed over the target, so a crash mid-write never leaves a
    /// truncated `permissions.json` behind. The temp name is unique per
    /// call so concurrent saves never share a file (#91).
    pub fn save_to(&self, path: &str) -> Result<(), BotErr> {
        let json = self.to_json()?;
        // The temp name is unique per call so concurrent saves never share
        // a file (#91).
        let tmp = format!(
            "{path}.{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or_default()
        );

        std::fs::write(&tmp, json).map_err(|e| {
            BotError::new(
                format!("failed to write {tmp}: {e}"),
                ErrorKind::Other,
                ErrorOrigin::Internal,
            )
        })?;

        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            BotError::new(
                format!("failed to replace {path}: {e}"),
                ErrorKind::Other,
                ErrorOrigin::Internal,
            )
        })?;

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
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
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

    #[test]
    fn read_and_exec_are_evaluated_independently() {
        let h = PermissionsHandler::from_json(
            r#"{
                "111": {
                    "name": "Test",
                    "commands": {
                        "visible_only": { "roles": { "allowed": "private", "minViewer": "public" } },
                        "runnable_only": { "roles": { "allowed": "public", "minViewer": "private" } },
                        "both_roles": { "roles": { "allowed": ["777"], "minViewer": ["888"] } }
                    }
                }
            }"#,
        )
        .unwrap();

        // public read + private exec: everyone sees, nobody runs.
        let access = h.resolve("111", "visible_only", &[], false);
        assert!(access.read);
        assert!(!access.exec);

        // public exec + private read: everyone runs, nobody sees.
        let access = h.resolve("111", "runnable_only", &[], false);
        assert!(!access.read);
        assert!(access.exec);

        // Independent role lists per dimension.
        let access = h.resolve("111", "both_roles", &["777".to_string()], false);
        assert!(!access.read);
        assert!(access.exec);
        let access = h.resolve("111", "both_roles", &["888".to_string()], false);
        assert!(access.read);
        assert!(!access.exec);

        // Administrators pass on both dimensions.
        let access = h.resolve("111", "both_roles", &[], true);
        assert!(access.read && access.exec);

        // The old `is_allowed` helper agrees with resolve's exec.
        assert!(h.is_allowed("111", "runnable_only", &[], false));
        assert!(!h.can_view("111", "runnable_only", &[], false));
    }

    #[test]
    fn min_viewer_defaults_to_private() {
        let h = PermissionsHandler::from_json(
            r#"{
                "111": {
                    "name": "Test",
                    "commands": { "cmd": { "roles": { "allowed": "public" } } }
                }
            }"#,
        )
        .unwrap();

        // No `minViewer` key: read stays private, exec is public.
        let access = h.resolve("111", "cmd", &[], false);
        assert!(access.exec);
        assert!(!access.read);
    }

    #[test]
    fn set_min_viewer_takes_effect_immediately() {
        let mut h = handler();
        assert!(!h.can_view("111", "private_cmd", &[], false));

        h.set_min_viewer("111", "private_cmd", "public").unwrap();
        assert!(h.can_view("111", "private_cmd", &[], false));
        // Exec untouched by the read change.
        assert!(!h.is_allowed("111", "private_cmd", &[], false));

        // Setting a dimension on an unknown command creates the entry with
        // the other dimension at its default (private).
        h.set_min_viewer("222", "new_cmd", "public").unwrap();
        assert!(h.can_view("222", "new_cmd", &[], false));
        assert!(!h.is_allowed("222", "new_cmd", &[], false));

        h.set_allowed("222", "new_cmd", "public").unwrap();
        assert!(h.is_allowed("222", "new_cmd", &[], false));
    }

    #[test]
    fn json_round_trip_preserves_min_viewer() {
        let json = r#"{
            "111": {
                "name": "Test",
                "commands": {
                    "cmd": { "roles": { "allowed": ["999"], "minViewer": "public" } }
                }
            }
        }"#;
        let h = PermissionsHandler::from_json(json).unwrap();

        let serialized = h.to_json().unwrap();
        let reloaded = PermissionsHandler::from_json(&serialized).unwrap();

        let access = reloaded.resolve("111", "cmd", &["999".to_string()], false);
        assert!(access.read && access.exec);
        assert_eq!(reloaded.to_json().unwrap(), serialized);
    }

    #[test]
    fn allowed_to_storage_serializes_the_three_policies() {
        use super::{Allowed, CommandRoles, Keyword};

        assert_eq!(
            PermissionsHandler::allowed_to_storage(&Some(CommandRoles::default())),
            "private"
        );
        let public = CommandRoles {
            allowed: Allowed::Keyword(Keyword::Public),
            min_viewer: Allowed::Keyword(Keyword::Private),
        };
        assert_eq!(
            PermissionsHandler::allowed_to_storage(&Some(public)),
            "public"
        );
        let roles = CommandRoles {
            allowed: Allowed::Roles(vec!["111".into(), "222".into()]),
            min_viewer: Allowed::Keyword(Keyword::Private),
        };
        assert_eq!(
            PermissionsHandler::allowed_to_storage(&Some(roles)),
            "111,222"
        );
        assert_eq!(PermissionsHandler::allowed_to_storage(&None), "private");
    }

    #[test]
    fn save_to_writes_atomically_and_leaves_no_temp_file() {
        let path = std::env::temp_dir().join(format!(
            "miyritsu-perms-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        let path = path.to_str().unwrap();

        let mut h = handler();
        h.set_min_viewer("111", "private_cmd", "public").unwrap();
        h.save_to(path).unwrap();

        let reloaded = PermissionsHandler::load_from(path).unwrap();
        assert!(reloaded.can_view("111", "private_cmd", &[], false));

        // The temporary file is gone; only the target remains.
        let leftovers: Vec<_> = std::fs::read_dir(std::path::Path::new(path).parent().unwrap())
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name().into_string().unwrap();
                name.starts_with(
                    std::path::Path::new(path)
                        .file_name()
                        .unwrap()
                        .to_str()
                        .unwrap(),
                )
                .then_some(name)
            })
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
        let _ = std::fs::remove_file(path);
    }
}
