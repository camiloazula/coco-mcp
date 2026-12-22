//! The rules counted over a package's files together.
//!
//! They count the names used twice, and each `impl` far from its type.

use std::collections::{BTreeMap, BTreeSet};

use crate::items::ItemFacts;
use crate::ratchet::Rows;
use crate::sources::SourceFile;

/// The file names a package may use more than once.
///
/// Each names its folder's role, not its subject.
const SHARED_FILE_NAMES: [&str; 5] = ["mod.rs", "lib.rs", "main.rs", "tests.rs", "build.rs"];

/// What a package's production files say of each name.
#[derive(Default)]
struct Package<'a> {
    /// Each file name, with the paths that have it.
    file_names: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// Each type name, with the files that declare it.
    homes: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// Each struct, with the types its named fields hold.
    held: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// The types that may be a part of another.
    parts: BTreeSet<&'a str>,
    /// Each file, with the types it writes an inherent `impl` for.
    inherent_impls: Vec<(&'a str, &'a [String])>,
}

impl<'a> Package<'a> {
    /// Adds what one production file declares.
    fn read(&mut self, file: &'a SourceFile, facts: &'a ItemFacts) {
        let path = file.path.as_str();
        if !SHARED_FILE_NAMES.contains(&file.name()) {
            self.file_names.entry(file.name()).or_default().insert(path);
        }
        for name in &facts.declared {
            self.homes.entry(name).or_default().insert(path);
        }
        for (whole, fields) in &facts.held {
            let held = self.held.entry(whole).or_default();
            held.extend(fields.iter().map(String::as_str));
        }
        self.parts.extend(facts.parts.iter().map(String::as_str));
        self.inherent_impls.push((path, &facts.inherent_impls));
    }

    /// Returns the one file that declares `name`, or none if two do.
    fn home(&self, name: &str) -> Option<&'a str> {
        let home = self.homes.get(name)?;
        (home.len() == 1).then(|| home.first().copied())?
    }

    /// Whether the file at `path` declares a part of `whole`, at any depth.
    ///
    /// A name declared twice in the package has no part: which of the two
    /// holds it is not known.
    fn declares_a_part(&self, path: &str, whole: &str) -> bool {
        if self.home(whole).is_none() {
            return false;
        }
        let mut seen = BTreeSet::new();
        let mut left = vec![whole];
        while let Some(holder) = left.pop() {
            for part in self.held.get(holder).into_iter().flatten() {
                let Some(home) = self.home(part).filter(|_| self.parts.contains(part)) else {
                    continue;
                };
                if home == path {
                    return true;
                }
                if seen.insert(*part) {
                    left.push(part);
                }
            }
        }
        false
    }

    /// Returns each type with the files that write an `impl` for it from afar.
    fn foreign_impls(&self) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
        let mut foreign: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (path, targets) in &self.inherent_impls {
            for target in *targets {
                let elsewhere = self
                    .homes
                    .get(target.as_str())
                    .is_some_and(|home| !home.contains(path));
                if elsewhere && !self.declares_a_part(path, target) {
                    foreign.entry(target).or_default().insert(path);
                }
            }
        }
        foreign
    }
}

/// Adds the rows of every package to `rows`, over its production `files`.
pub(crate) fn add_package_rows(files: &[(&SourceFile, ItemFacts)], rows: &mut Rows) {
    let mut packages: BTreeMap<&str, Package<'_>> = BTreeMap::new();
    for (file, facts) in files {
        packages.entry(&file.package).or_default().read(file, facts);
    }
    for (folder, package) in &packages {
        let foreign = package.foreign_impls();
        for (rule, named, least) in [
            ("duplicate-file-name", &package.file_names, 2),
            ("duplicate-type-name", &package.homes, 2),
            ("foreign-impl", &foreign, 1),
        ] {
            for (name, paths) in named.iter().filter(|(_, paths)| paths.len() >= least) {
                rows.insert((rule.to_owned(), format!("{folder}::{name}")), paths.len());
            }
        }
    }
}
