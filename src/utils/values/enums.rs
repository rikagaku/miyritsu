use strum_macros::{Display, EnumIter};

#[derive(PartialEq, Debug)]
pub enum EmojiFormat {
    Unicode,
    Custom,
    Discord,
}

#[derive(EnumIter, Display)]
pub enum SupportedLocales {
    #[strum(serialize = "en-US")]
    EnUs,
    #[strum(serialize = "pt-BR")]
    PtBr,
}
