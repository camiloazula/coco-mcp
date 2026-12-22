//! The rules read from a file's items.
//!
//! They count its types, their `impl`s, its modules and the names that say
//! nothing.

use proc_macro2::Span;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Expr, Fields, GenericArgument, ImplItem, Item, Meta, PathArguments, Signature,
    Token, TraitItem, Type, UseTree,
};

use crate::errors;

/// The most named fields a struct may have.
const MAX_FIELDS: usize = 20;

/// The most lines an inline test module may have, its braces included.
const MAX_TEST_MODULE_LINES: usize = 80;

/// The types a part is read through.
///
/// A struct that holds an `Arc<Mutex<Log>>` holds a `Log`.
const WRAPPERS: [&str; 10] = [
    "Option", "Vec", "Box", "Arc", "Rc", "RefCell", "Mutex", "RwLock", "HashMap", "BTreeMap",
];

/// The module names that say nothing of what the module holds.
pub(crate) const VAGUE_MODULES: [&str; 12] = [
    "util", "utils", "helper", "helpers", "misc", "common", "support", "types", "manager",
    "handlers", "base", "stuff",
];

/// The endings of a type's name that say a type exists, not what it is.
const VAGUE_TYPE_ENDS: [&str; 8] = [
    "Manager", "Helper", "Util", "Utils", "Info", "Handler", "Wrapper", "Impl",
];

/// The function names that are a verb with no object.
const VAGUE_FUNCTIONS: [&str; 7] = [
    "handle", "process", "execute", "perform", "go", "work", "do_it",
];

/// The beginnings of a function's name that say nothing of what it does.
const VAGUE_FUNCTION_STARTS: [&str; 3] = ["handle_", "do_", "run_with_"];

/// The endings of a function's name that say nothing of what it does.
const VAGUE_FUNCTION_ENDS: [&str; 4] = ["_inner", "_impl", "_helper", "_2"];

/// The name of an out-of-line `#[cfg(test)] mod name;`.
pub(crate) struct TestModule(pub(crate) String);

/// What the production code of one file declares and counts.
#[derive(Default)]
pub(crate) struct ItemFacts {
    /// Each struct over [`MAX_FIELDS`], with its named fields.
    pub(crate) wide_structs: Vec<(String, usize)>,
    /// The structs, enums, unions and traits it declares.
    pub(crate) declared: Vec<String>,
    /// The types a whole may hold as a part.
    ///
    /// They are the structs with named fields, and the enums.
    pub(crate) parts: Vec<String>,
    /// Each struct with the types its named fields hold.
    pub(crate) held: Vec<(String, Vec<String>)>,
    /// The types it writes an inherent `impl` for.
    pub(crate) inherent_impls: Vec<String>,
    /// How many structs, enums, unions and `impl`s it writes.
    pub(crate) type_items: usize,
    /// How many of its imports are globs, a crate's `prelude` aside.
    pub(crate) glob_imports: usize,
    /// How many of its inline test modules are too long.
    pub(crate) long_test_modules: usize,
    /// The line its first `#[cfg(test)]` item starts on, if it has one.
    pub(crate) first_test_line: Option<usize>,
    /// How many child modules it declares.
    pub(crate) child_modules: usize,
    /// How many of its names say nothing.
    pub(crate) vague_names: usize,
    /// How many places write an error as text.
    pub(crate) string_errors: usize,
    /// How many `map_err`s only turn an error into text.
    pub(crate) stringified_errors: usize,
}

/// Returns the facts of the production code of `file`.
pub(crate) fn item_facts(file: &syn::File) -> ItemFacts {
    let mut facts = ItemFacts::default();
    facts.visit_file(file);
    facts.child_modules = file
        .items
        .iter()
        .filter(|item| matches!(item, Item::Mod(module) if !is_test_code(&module.attrs)))
        .count();
    facts
}

/// Returns the out-of-line test modules `items` declare.
pub(crate) fn test_modules(items: &[Item]) -> Vec<TestModule> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Mod(module) if module.content.is_none() && is_test_code(&module.attrs) => {
                Some(TestModule(module.ident.to_string()))
            }
            _ => None,
        })
        .collect()
}

/// Whether `attributes` hold a `#[cfg]` that names `test`.
///
/// It may be inside an `all` or an `any`, such as `#[cfg(all(test, unix))]`.
fn is_test_code(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<Meta>()
                .is_ok_and(|predicate| names_test(&predicate))
    })
}

/// Whether a `cfg` predicate is `test`, or an `all` or `any` that holds it.
fn names_test(predicate: &Meta) -> bool {
    match predicate {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") || list.path.is_ident("any") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|inner| inner.iter().any(names_test)),
        _ => false,
    }
}

/// Returns how many globs `tree` holds, but for those of a `prelude`.
fn glob_imports(tree: &UseTree, in_prelude: bool) -> usize {
    match tree {
        UseTree::Path(path) => glob_imports(&path.tree, path.ident == "prelude"),
        UseTree::Group(group) => group
            .items
            .iter()
            .map(|tree| glob_imports(tree, in_prelude))
            .sum(),
        UseTree::Glob(_) => usize::from(!in_prelude),
        UseTree::Name(_) | UseTree::Rename(_) => 0,
    }
}

impl ItemFacts {
    /// Records a `#[cfg(test)]` item, which no production rule reads further.
    fn skip_test_item(&mut self, item: &Item) {
        let line = |span: Span| span.start().line;
        self.first_test_line.get_or_insert(line(item.span()));
        if let Item::Mod(module) = item
            && let Some((brace, _)) = &module.content
        {
            let lines = brace.span.close().end().line - line(module.mod_token.span()) + 1;
            self.long_test_modules += usize::from(lines > MAX_TEST_MODULE_LINES);
        }
    }

    /// Records a type declared as `name`.
    fn declare(&mut self, name: &syn::Ident) {
        let name = name.to_string();
        self.vague_names += usize::from(is_vague_type(&name));
        self.declared.push(name);
    }

    /// Records a struct, with what its named fields hold.
    fn declare_struct(&mut self, item: &syn::ItemStruct) {
        self.declare(&item.ident);
        let Fields::Named(fields) = &item.fields else {
            return;
        };
        let name = item.ident.to_string();
        if fields.named.len() > MAX_FIELDS {
            self.wide_structs.push((name.clone(), fields.named.len()));
        }
        let mut held = Vec::new();
        for field in &fields.named {
            held_types(&field.ty, &mut held);
        }
        self.held.push((name.clone(), held));
        self.parts.push(name);
    }
}

impl<'ast> Visit<'ast> for ItemFacts {
    fn visit_item(&mut self, item: &'ast Item) {
        if is_test_code(item_attributes(item)) {
            self.skip_test_item(item);
            return;
        }
        match item {
            Item::Struct(item) => {
                self.type_items += 1;
                self.declare_struct(item);
            }
            Item::Enum(item) => {
                self.type_items += 1;
                self.declare(&item.ident);
                self.parts.push(item.ident.to_string());
            }
            Item::Union(item) => {
                self.type_items += 1;
                self.declare(&item.ident);
            }
            Item::Trait(item) => self.declare(&item.ident),
            Item::Use(item) => self.glob_imports += glob_imports(&item.tree, false),
            Item::Impl(item) => {
                self.type_items += 1;
                if let (None, Type::Path(path)) = (&item.trait_, &*item.self_ty) {
                    let named = path.path.segments.last().map(|last| last.ident.to_string());
                    self.inherent_impls.extend(named);
                }
            }
            Item::Mod(module) if module.content.is_some() => {
                let name = module.ident.to_string();
                self.vague_names += usize::from(VAGUE_MODULES.contains(&name.as_str()));
            }
            Item::Type(item) => {
                self.string_errors += usize::from(errors::is_text(&item.ty));
            }
            _ => {}
        }
        visit::visit_item(self, item);
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        let is_test = matches!(item, ImplItem::Fn(method) if is_test_code(&method.attrs));
        if !is_test {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        let is_test = matches!(item, TraitItem::Fn(method) if is_test_code(&method.attrs));
        if !is_test {
            visit::visit_trait_item(self, item);
        }
    }

    fn visit_signature(&mut self, signature: &'ast Signature) {
        self.vague_names += usize::from(is_vague_function(&signature.ident.to_string()));
        visit::visit_signature(self, signature);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.string_errors += usize::from(errors::names_text_error(path));
        visit::visit_path(self, path);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let argument: Option<&Expr> = call.args.first();
        if call.method == "map_err" && argument.is_some_and(errors::makes_text) {
            self.stringified_errors += 1;
        }
        visit::visit_expr_method_call(self, call);
    }
}

/// Returns the attributes of `item`, or none for one that has no name.
fn item_attributes(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

/// Adds the types `written` holds to `held`, each by its last name.
///
/// A type in [`WRAPPERS`] is read through. Any other type stands for itself,
/// so a handle such as `Entity<Workspace>` holds no `Workspace`.
fn held_types(written: &Type, held: &mut Vec<String>) {
    let Type::Path(path) = written else {
        return;
    };
    let Some(last) = path.path.segments.last() else {
        return;
    };
    let name = last.ident.to_string();
    if !WRAPPERS.contains(&name.as_str()) {
        held.push(name);
        return;
    }
    if let PathArguments::AngleBracketed(arguments) = &last.arguments {
        for argument in &arguments.args {
            if let GenericArgument::Type(inner) = argument {
                held_types(inner, held);
            }
        }
    }
}

/// Whether `name` is `Base`, or its last word is one of [`VAGUE_TYPE_ENDS`].
fn is_vague_type(name: &str) -> bool {
    let last_word = name
        .rfind(|letter: char| letter.is_ascii_uppercase())
        .map_or(name, |start| &name[start..]);
    name == "Base" || VAGUE_TYPE_ENDS.contains(&last_word)
}

/// Whether a function's `name` says nothing of what it does.
///
/// It is a verb with no object, or begins or ends in a word that says nothing.
fn is_vague_function(name: &str) -> bool {
    VAGUE_FUNCTIONS.contains(&name)
        || VAGUE_FUNCTION_STARTS
            .iter()
            .any(|start| name.starts_with(start))
        || VAGUE_FUNCTION_ENDS.iter().any(|end| name.ends_with(end))
}
