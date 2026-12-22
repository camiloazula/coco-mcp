//! The rules that keep an error a type a caller can match.
//!
//! They count an error written as text, and one made text on its way up.

use syn::{Expr, GenericArgument, PathArguments, Stmt, Type};

/// Whether `path` names a `Result` whose error is text.
///
/// It may be the type itself, `Result<_, String>`, or a turbofish on one of
/// its variants, `Ok::<_, String>`.
pub(crate) fn names_text_error(path: &syn::Path) -> bool {
    path.segments.iter().any(|segment| {
        let names_result = ["Result", "Ok", "Err"]
            .iter()
            .any(|name| segment.ident == name);
        names_result && error_type(&segment.arguments).is_some_and(is_text)
    })
}

/// Returns the second type of `<T, E>`, which is a result's error.
fn error_type(arguments: &PathArguments) -> Option<&Type> {
    let PathArguments::AngleBracketed(arguments) = arguments else {
        return None;
    };
    arguments
        .args
        .iter()
        .filter_map(|argument| match argument {
            GenericArgument::Type(written) => Some(written),
            _ => None,
        })
        .nth(1)
}

/// Whether `written` is text: `String`, `&str`, `Box<str>` or `Cow<str>`.
pub(crate) fn is_text(written: &Type) -> bool {
    match written {
        Type::Reference(reference) => is_named(&reference.elem, "str"),
        Type::Path(path) => {
            let Some(last) = path.path.segments.last() else {
                return false;
            };
            let holds_str = matches!(&last.arguments, PathArguments::AngleBracketed(arguments)
                if arguments.args.iter().any(|argument| matches!(argument,
                    GenericArgument::Type(inner) if is_named(inner, "str"))));
            last.ident == "String" || (holds_str && (last.ident == "Box" || last.ident == "Cow"))
        }
        _ => false,
    }
}

/// Whether `written` is the one name `name`.
fn is_named(written: &Type, name: &str) -> bool {
    matches!(written, Type::Path(path) if path.path.is_ident(name))
}

/// Whether `argument`, given to `map_err`, only makes the error text.
///
/// It is a path to a `to_string`, or a closure that is a `to_string()` call or
/// a `format!` and nothing else.
pub(crate) fn makes_text(argument: &Expr) -> bool {
    match argument {
        Expr::Path(path) => path
            .path
            .segments
            .last()
            .is_some_and(|last| last.ident == "to_string"),
        Expr::Closure(closure) => is_only_text(&closure.body),
        _ => false,
    }
}

/// Whether `body` is a `to_string()` call or a `format!`, alone or in a block.
fn is_only_text(body: &Expr) -> bool {
    match body {
        Expr::MethodCall(call) => call.method == "to_string" && call.args.is_empty(),
        Expr::Macro(called) => is_format(&called.mac),
        Expr::Paren(inner) => is_only_text(&inner.expr),
        Expr::Block(block) => match &block.block.stmts[..] {
            [Stmt::Expr(inner, None)] => is_only_text(inner),
            [Stmt::Macro(called)] => called.semi_token.is_none() && is_format(&called.mac),
            _ => false,
        },
        _ => false,
    }
}

/// Whether a macro call is a `format!`.
fn is_format(called: &syn::Macro) -> bool {
    called
        .path
        .segments
        .last()
        .is_some_and(|last| last.ident == "format")
}
