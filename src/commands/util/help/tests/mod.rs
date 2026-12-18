#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use std::collections::HashMap;

use super::view::{build_model, Model};
use crate::handlers::permission::CommandAccess as Access;
use crate::{commands, BotData};

mod catalog;
mod navigation;
mod widgets;

type Command = poise::Command<BotData, crate::handlers::error::BotErr>;

fn access(read: bool, exec: bool) -> Access {
    Access { read, exec }
}

fn all_commands() -> Vec<Command> {
    commands::get_commands()
}

fn model_with(cases: &[(&str, Access)], locale: &str) -> Model {
    let commands = all_commands();
    let map: HashMap<&str, Access> = cases.iter().copied().collect();
    build_model(&commands, locale, |root| {
        map.get(root).copied().unwrap_or(Access {
            read: false,
            exec: false,
        })
    })
}

fn model_all(locale: &str) -> Model {
    let commands = all_commands();
    build_model(&commands, locale, |_| access(true, true))
}

fn walk<'a>(command: &'a Command, path: &str, f: &mut impl FnMut(&str, &'a Command)) {
    f(path, command);
    for sub in &command.subcommands {
        walk(sub, &format!("{path}.{}", sub.name), f);
    }
}

fn for_each_command(mut f: impl FnMut(&str, &Command)) {
    let commands = all_commands();
    for command in &commands {
        walk(command, &command.name, &mut f);
    }
}

fn command_tree_paths() -> Vec<String> {
    let mut paths = Vec::new();
    for_each_command(|path, _| paths.push(path.to_string()));
    paths
}
