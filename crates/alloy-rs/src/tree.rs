//! A game's file tree, and the recipe's ops applied to it.

use std::collections::{BTreeMap, BTreeSet};

use crate::recipe::{Op, Recipe};
use crate::{Error, Extent, Layout, Result};

/// Where a file's bytes are.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Data {
    /// `len` bytes at `offset` in input `input`'s image.
    Input {
        input: usize,
        offset: u64,
        len: u64,
    },
    /// The recipe's payload file, `len` bytes long.
    Payload {
        file: String,
        len: u64,
    },
    Patched(Layout),
}

impl Data {
    pub fn len(&self) -> u64 {
        match *self {
            Data::Input { len, .. } | Data::Payload { len, .. } => len,
            Data::Patched(ref layout) => layout.len(),
        }
    }

    pub fn layout(&self) -> Layout {
        let extent = match self {
            Data::Input { input, offset, len } => Extent::Input {
                input: *input,
                offset: *offset,
                len: *len,
            },
            Data::Payload { file, len } => Extent::Payload {
                file: file.clone(),
                offset: 0,
                len: *len,
            },
            Data::Patched(layout) => return layout.clone(),
        };
        Layout {
            extents: vec![extent],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Files by path, and every folder, empty or not, by path, both without a
/// trailing `/`. Paths sort as their UTF-8 bytes do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    pub files: BTreeMap<String, Data>,
    pub dirs: BTreeSet<String>,
}

fn bad(message: impl Into<String>) -> Error {
    Error::Recipe(message.into())
}

impl Tree {
    /// Add the folder `path`, unless a file has its name.
    fn add_dir(&mut self, path: &str) -> Result<()> {
        if self.files.contains_key(path) {
            return Err(bad(format!("\"{path}\" is a file")));
        }
        self.dirs.insert(path.to_string());
        Ok(())
    }

    /// Add `path`'s folders, up to the tree's top.
    fn add_parents(&mut self, path: &str) -> Result<()> {
        let mut at = path;
        while let Some((parent, _)) = at.rsplit_once('/') {
            self.add_dir(parent)?;
            at = parent;
        }
        Ok(())
    }

    /// Put the file `path`, its folders made.
    pub fn insert(&mut self, path: String, data: Data) -> Result<()> {
        if self.dirs.contains(&path) {
            return Err(bad(format!("\"{path}\" is a folder")));
        }
        self.add_parents(&path)?;
        self.files.insert(path, data);
        Ok(())
    }

    /// The files and folders under the folder `prefix`, ending in `/`, each
    /// path without it.
    pub(crate) fn under<'a>(&'a self, prefix: &'a str) -> (Vec<(&'a str, &'a Data)>, Vec<&'a str>) {
        let files = self
            .files
            .range(prefix.to_string()..)
            .take_while(|(path, _)| path.starts_with(prefix))
            .map(|(path, data)| (&path[prefix.len()..], data))
            .collect();
        let dirs = self
            .dirs
            .range(prefix.to_string()..)
            .take_while(|path| path.starts_with(prefix))
            .map(|path| &path[prefix.len()..])
            .collect();
        (files, dirs)
    }

    /// Apply `recipe`'s ops to this, input 0's tree, `inputs` all inputs'
    /// trees. A delta patches the file left by the preceding operations.
    pub fn apply(
        mut self,
        recipe: &Recipe,
        inputs: &[Tree],
        mut payload: impl FnMut(&str, Option<Data>) -> Result<Data>,
    ) -> Result<Tree> {
        for op in &recipe.ops {
            match op {
                Op::Take { path, from, to } => {
                    let source = &inputs[*from];
                    if path.ends_with('/') {
                        if !source.dirs.contains(path.trim_end_matches('/')) {
                            return Err(bad(format!("no folder \"{path}\" in input {from}")));
                        }
                        let (files, dirs) = source.under(path);
                        self.add_dir(to.trim_end_matches('/'))?;
                        self.add_parents(to.trim_end_matches('/'))?;
                        for dir in dirs {
                            self.add_dir(&format!("{to}{dir}"))?;
                        }
                        for (file, data) in files {
                            self.insert(format!("{to}{file}"), data.clone())?;
                        }
                    } else {
                        let data = source
                            .files
                            .get(path)
                            .ok_or_else(|| bad(format!("no file \"{path}\" in input {from}")))?;
                        self.insert(to.clone(), data.clone())?;
                    }
                }
                Op::Replace { path, file } => {
                    if !self.files.contains_key(path) {
                        return Err(bad(format!("replace: no file \"{path}\"")));
                    }
                    let data = payload(file, None)?;
                    self.files.insert(path.clone(), data);
                }
                Op::Add { path, file } => {
                    if self.files.contains_key(path) {
                        return Err(bad(format!("add: \"{path}\" is already there")));
                    }
                    self.insert(path.clone(), payload(file, None)?)?;
                }
                Op::Delete { path } => {
                    if path.ends_with('/') {
                        let dir = path.trim_end_matches('/');
                        if !self.dirs.remove(dir) {
                            return Err(bad(format!("delete: no folder \"{path}\"")));
                        }
                        self.files
                            .retain(|file, _| !file.starts_with(path.as_str()));
                        self.dirs.retain(|other| !other.starts_with(path.as_str()));
                    } else if self.files.remove(path).is_none() {
                        return Err(bad(format!("delete: no file \"{path}\"")));
                    }
                }
                Op::Delta { path, file } => {
                    let source = self
                        .files
                        .remove(path)
                        .ok_or_else(|| bad(format!("delta: no file {path:?}")))?;
                    self.files
                        .insert(path.clone(), payload(file, Some(source))?);
                }
                // Applied before parsing the input tree.
                Op::Image { .. } => {}
            }
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(input: usize, offset: u64) -> Data {
        Data::Input {
            input,
            offset,
            len: 1,
        }
    }

    fn tree(input_index: usize, files: &[&str]) -> Tree {
        let mut tree = Tree::default();
        for (i, path) in files.iter().enumerate() {
            tree.insert(path.to_string(), input(input_index, i as u64))
                .unwrap();
        }
        tree
    }

    fn recipe(ops: &str) -> Recipe {
        let sha1 = "0".repeat(40);
        Recipe::parse(
            &format!(
                "version = 1\nname = \"t\"\nplatform = \"3ds\"\n\
                 [[inputs]]\nsha1 = \"{sha1}\"\n[[inputs]]\nsha1 = \"{sha1}\"\n{ops}"
            ),
            Some("payload".into()),
        )
        .unwrap()
    }

    #[test]
    fn a_folder_take_lays_the_folder_over_the_base_s() {
        let base = tree(0, &["romfs/en/a", "romfs/en/only-en", "romfs/x"]);
        let other = tree(1, &["romfs/jp/a", "romfs/jp/only-jp", "romfs/jp/sub/b"]);
        let recipe = recipe("[[ops]]\ntake = \"romfs/jp/\"\nfrom = 1\nto = \"romfs/en/\"");
        let out = base
            .clone()
            .apply(&recipe, &[base, other], |_, _| unreachable!())
            .unwrap();
        let files: Vec<(&str, &Data)> = out.files.iter().map(|(p, d)| (p.as_str(), d)).collect();
        assert_eq!(
            files,
            [
                ("romfs/en/a", &input(1, 0)),
                ("romfs/en/only-en", &input(0, 1)),
                ("romfs/en/only-jp", &input(1, 1)),
                ("romfs/en/sub/b", &input(1, 2)),
                ("romfs/x", &input(0, 2)),
            ]
        );
        assert!(out.dirs.contains("romfs/en/sub"));
    }

    #[test]
    fn ops_that_do_not_fit_the_tree_fail() {
        let base = tree(0, &["romfs/a"]);
        let inputs = [base.clone(), tree(1, &["romfs/b", "romfs/d/a/x"])];
        for ops in [
            "[[ops]]\ntake = \"romfs/a\"\nfrom = 1",
            "[[ops]]\ntake = \"romfs/none/\"\nfrom = 1",
            "[[ops]]\nreplace = \"romfs/b\"\nfile = \"b\"",
            "[[ops]]\nadd = \"romfs/a\"\nfile = \"a\"",
            "[[ops]]\ndelete = \"romfs/b\"",
            "[[ops]]\ndelete = \"romfs/b/\"",
            // a folder where the base has a file
            "[[ops]]\ntake = \"romfs/d/\"\nfrom = 1\nto = \"romfs/\"",
            "[[ops]]\nadd = \"romfs/a/x\"\nfile = \"x\"",
        ] {
            assert!(
                base.clone()
                    .apply(&recipe(ops), &inputs, |file, _| Ok(Data::Payload {
                        file: file.into(),
                        len: 1
                    }))
                    .is_err(),
                "{ops}"
            );
        }
    }

    #[test]
    fn files_are_added_replaced_and_deleted() {
        let base = tree(0, &["romfs/a", "romfs/d/b", "romfs/d/e/c"]);
        let recipe = recipe(
            "[[ops]]\nreplace = \"romfs/a\"\nfile = \"new-a\"\n\
             [[ops]]\nadd = \"romfs/n/n\"\nfile = \"n\"\n\
             [[ops]]\ndelete = \"romfs/d/\"",
        );
        let out = base
            .clone()
            .apply(&recipe, &[base], |file, _| {
                Ok(Data::Payload {
                    file: file.into(),
                    len: 7,
                })
            })
            .unwrap();
        assert_eq!(out.files.len(), 2);
        assert_eq!(
            out.files["romfs/a"],
            Data::Payload {
                file: "new-a".into(),
                len: 7
            }
        );
        assert_eq!(out.dirs.iter().collect::<Vec<_>>(), ["romfs", "romfs/n"]);
    }
}
