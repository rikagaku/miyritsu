//! Static catalog metadata for the interactive help command.
//!
//! The catalog keeps the narrative content in `locales/help.yml` and the
//! navigational facts (category, order, related pages) here. Tests compare
//! this table against the registered command tree so no command can ship
//! without a page.

/// A help category shown on the home view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Utilities,
    Moderation,
    Cases,
    Topcases,
    Automations,
    Configuration,
}

impl Category {
    /// Categories in the order the home view lists them.
    pub const ALL: [Category; 6] = [
        Category::Utilities,
        Category::Moderation,
        Category::Cases,
        Category::Topcases,
        Category::Automations,
        Category::Configuration,
    ];

    /// Stable id used in component values and locale keys.
    pub fn id(self) -> &'static str {
        match self {
            Category::Utilities => "utilities",
            Category::Moderation => "moderation",
            Category::Cases => "cases",
            Category::Topcases => "topcases",
            Category::Automations => "automations",
            Category::Configuration => "configuration",
        }
    }

    /// Parse a stable category id coming from a select menu.
    pub fn from_id(id: &str) -> Option<Category> {
        Category::ALL
            .into_iter()
            .find(|category| category.id() == id)
    }
}

/// Metadata attached to one command or subcommand page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    /// Base command path, e.g. `config.log_channel`.
    pub path: &'static str,
    /// Category shown on the home and category views.
    pub category: Category,
    /// Related pages linked as buttons from the detail view.
    pub related: &'static [&'static str],
}

/// Every page the guide knows about, in display order within each category.
pub const CATALOG: &[Meta] = &[
    // Utilities
    Meta {
        path: "help",
        category: Category::Utilities,
        related: &["ping", "feedback"],
    },
    Meta {
        path: "ping",
        category: Category::Utilities,
        related: &["help"],
    },
    Meta {
        path: "feedback",
        category: Category::Utilities,
        related: &["ping", "help"],
    },
    Meta {
        path: "pearl",
        category: Category::Utilities,
        related: &["config.pearl_channel"],
    },
    Meta {
        path: "ticket",
        category: Category::Utilities,
        related: &["suggest"],
    },
    Meta {
        path: "suggest",
        category: Category::Utilities,
        related: &["suggest.tally", "ticket"],
    },
    Meta {
        path: "suggest.tally",
        category: Category::Utilities,
        related: &["suggest"],
    },
    // Moderation
    Meta {
        path: "kick",
        category: Category::Moderation,
        related: &["case", "ban", "warn"],
    },
    Meta {
        path: "ban",
        category: Category::Moderation,
        related: &["case", "punishment.undo", "kick"],
    },
    Meta {
        path: "mute",
        category: Category::Moderation,
        related: &["prevent", "case", "punishment.undo"],
    },
    Meta {
        path: "prevent",
        category: Category::Moderation,
        related: &["mute", "case"],
    },
    Meta {
        path: "warn",
        category: Category::Moderation,
        related: &["case", "punishment.reason"],
    },
    Meta {
        path: "clear",
        category: Category::Moderation,
        related: &["unsend"],
    },
    Meta {
        path: "unsend",
        category: Category::Moderation,
        related: &["clear", "movecontent"],
    },
    Meta {
        path: "movecontent",
        category: Category::Moderation,
        related: &["clear", "unsend"],
    },
    // Cases
    Meta {
        path: "case",
        category: Category::Cases,
        related: &["punishment", "punishment.undo", "punishment.reason"],
    },
    Meta {
        path: "punishment",
        category: Category::Cases,
        related: &["case", "punishment.list", "topcase.assign"],
    },
    Meta {
        path: "punishment.list",
        category: Category::Cases,
        related: &["case", "punishment.undo"],
    },
    Meta {
        path: "punishment.undo",
        category: Category::Cases,
        related: &["case", "punishment.reason"],
    },
    Meta {
        path: "punishment.reason",
        category: Category::Cases,
        related: &["case", "punishment.undo"],
    },
    // Topcases
    Meta {
        path: "topcase",
        category: Category::Topcases,
        related: &["case", "topcase.open", "topcase.assign"],
    },
    Meta {
        path: "topcase.open",
        category: Category::Topcases,
        related: &["topcase.view", "topcase.assign", "topcase.rename"],
    },
    Meta {
        path: "topcase.view",
        category: Category::Topcases,
        related: &["topcase.assign", "topcase.archive", "topcase.lock"],
    },
    Meta {
        path: "topcase.assign",
        category: Category::Topcases,
        related: &["case", "topcase.view"],
    },
    Meta {
        path: "topcase.rename",
        category: Category::Topcases,
        related: &["topcase.view", "topcase.open"],
    },
    Meta {
        path: "topcase.archive",
        category: Category::Topcases,
        related: &["topcase.lock", "topcase.view"],
    },
    Meta {
        path: "topcase.lock",
        category: Category::Topcases,
        related: &["topcase.archive", "topcase.view"],
    },
    Meta {
        path: "topcase.list",
        category: Category::Topcases,
        related: &["topcase.view", "topcase.open"],
    },
    // Automations
    Meta {
        path: "autoreport",
        category: Category::Automations,
        related: &["autoreport.create", "autoreport.list", "autoemote"],
    },
    Meta {
        path: "autoreport.create",
        category: Category::Automations,
        related: &["autoreport.edit", "autoreport.list", "autoreport.report"],
    },
    Meta {
        path: "autoreport.edit",
        category: Category::Automations,
        related: &["autoreport.list", "autoreport.remove"],
    },
    Meta {
        path: "autoreport.remove",
        category: Category::Automations,
        related: &["autoreport.list", "autoreport.create"],
    },
    Meta {
        path: "autoreport.list",
        category: Category::Automations,
        related: &["autoreport.create", "autoreport.edit", "autoreport.revert"],
    },
    Meta {
        path: "autoreport.revert",
        category: Category::Automations,
        related: &["autoreport.list", "autoreport.report"],
    },
    Meta {
        path: "autoreport.report",
        category: Category::Automations,
        related: &["autoreport.create", "autoreport.revert"],
    },
    Meta {
        path: "autoemote",
        category: Category::Automations,
        related: &["autoemote.create", "autoemote.list", "autoreport"],
    },
    Meta {
        path: "autoemote.create",
        category: Category::Automations,
        related: &["autoemote.edit", "autoemote.list"],
    },
    Meta {
        path: "autoemote.edit",
        category: Category::Automations,
        related: &["autoemote.list", "autoemote.remove"],
    },
    Meta {
        path: "autoemote.remove",
        category: Category::Automations,
        related: &["autoemote.list", "autoemote.create"],
    },
    Meta {
        path: "autoemote.list",
        category: Category::Automations,
        related: &["autoemote.create", "autoemote.edit"],
    },
    // Configuration
    Meta {
        path: "config",
        category: Category::Configuration,
        related: &[
            "config.log_channel",
            "config.pearl_channel",
            "config.command_permissions",
            "config.permissions",
        ],
    },
    Meta {
        path: "config.log_channel",
        category: Category::Configuration,
        related: &["config.pearl_channel", "config.permissions"],
    },
    Meta {
        path: "config.pearl_channel",
        category: Category::Configuration,
        related: &["pearl", "config.log_channel"],
    },
    Meta {
        path: "config.command_permissions",
        category: Category::Configuration,
        related: &["config.permissions", "config.log_channel"],
    },
    Meta {
        path: "config.permissions",
        category: Category::Configuration,
        related: &["config.command_permissions"],
    },
];

/// Find the metadata of one page.
pub fn meta(path: &str) -> Option<&'static Meta> {
    CATALOG.iter().find(|meta| meta.path == path)
}

/// Position of a page in the catalog, so views keep a stable order.
pub fn position(path: &str) -> Option<usize> {
    CATALOG.iter().position(|meta| meta.path == path)
}
