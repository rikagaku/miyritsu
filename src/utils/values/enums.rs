use strum_macros::{Display, EnumIter};

/// How an emoji is represented.
#[derive(PartialEq, Debug)]
pub enum EmojiFormat {
    Unicode,
    Custom,
    Discord,
}

/// Locales the bot ships translations for.
#[derive(EnumIter, Display)]
pub enum SupportedLocales {
    #[strum(serialize = "en-US")]
    EnUs,
    #[strum(serialize = "pt-BR")]
    PtBr,
}
