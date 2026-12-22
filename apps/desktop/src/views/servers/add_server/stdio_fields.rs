//! The fields of a server that Coco starts itself, over stdio.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{App, AppContext as _, Context, Entity, Window};
use mcp_core::ServerSpec;

use super::AddServerForm;
use crate::views::servers::server_fields::{
    FieldError, KeptText, join_pairs, parse_command, parse_cwd, parse_pairs, resolve,
};

/// The inputs, and the edited server's values as stored.
///
/// A stored value is saved again unchanged while its field's text is.
pub(super) struct StdioFields {
    pub(super) command: Entity<InputState>,
    pub(super) cwd: Entity<InputState>,
    pub(super) env: Entity<TextareaState>,
    kept: Option<StoredStdio>,
}

/// What a saved stdio server is started with.
struct StoredStdio {
    /// The program and its arguments.
    command: KeptText<(String, Vec<String>)>,
    cwd: KeptText<Option<PathBuf>>,
    env: KeptText<BTreeMap<String, String>>,
}

impl StdioFields {
    /// Returns the fields, holding `saved` when it is a stdio server.
    pub(super) fn new(
        saved: Option<&ServerSpec>,
        window: &mut Window,
        cx: &mut Context<AddServerForm>,
    ) -> Self {
        let stored = match saved {
            Some(ServerSpec::Stdio {
                command,
                args,
                env,
                cwd,
            }) => Some((command, args, env, cwd)),
            _ => None,
        };
        let (line, directory, pairs) = match stored {
            Some((command, args, env, cwd)) => (
                mcp_exchange::command_line(
                    std::iter::once(command.as_str()).chain(args.iter().map(String::as_str)),
                ),
                cwd.as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                join_pairs(env, '='),
            ),
            None => Default::default(),
        };
        let command = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("weather-server --units metric")
                .default_value(line)
        });
        let cwd = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("/path/to/project (empty: the app's own directory)")
                .default_value(directory)
        });
        let env = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("KEY=value, one per line")
                .rows(3)
                .default_value(pairs)
        });
        // Kept against the text the inputs hold rather than the text given
        // to them: a single-line input drops line breaks.
        let kept = stored.map(|(program, args, vars, path)| StoredStdio {
            command: KeptText::new(command.read(cx).value(), (program.clone(), args.clone())),
            cwd: KeptText::new(cwd.read(cx).value(), path.clone()),
            env: KeptText::new(env.read(cx).value(), vars.clone()),
        });
        Self {
            command,
            cwd,
            env,
            kept,
        }
    }

    /// Returns how to start the server the fields describe.
    pub(super) fn spec(&self, cx: &App) -> Result<ServerSpec, FieldError> {
        let kept = self.kept.as_ref();
        let (command, args) = resolve(
            kept.map(|kept| &kept.command),
            &self.command.read(cx).value(),
            parse_command,
        )?;
        let cwd = resolve(
            kept.map(|kept| &kept.cwd),
            &self.cwd.read(cx).value(),
            |text| Ok(parse_cwd(text)),
        )?;
        let env = resolve(
            kept.map(|kept| &kept.env),
            &self.env.read(cx).value(),
            |text| parse_pairs(text, '='),
        )?;
        Ok(ServerSpec::Stdio {
            command,
            args,
            env,
            cwd,
        })
    }
}
