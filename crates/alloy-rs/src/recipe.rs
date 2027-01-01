//! A recipe, as its TOML gives it: the games it is made from, by their DAT
//! hashes, and the ops that make it from their files.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// The recipe format's version this crate reads.
pub const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    version: u32,
    name: String,
    platform: String,
    notes: Option<String>,
    builder: Option<Builder>,
    inputs: Vec<Input>,
    #[serde(default)]
    ops: Vec<RawOp>,
    output: Option<Output>,
}

/// An op as TOML gives it: a table whose first key names what it does.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOp {
    take: Option<String>,
    replace: Option<String>,
    add: Option<String>,
    delete: Option<String>,
    delta: Option<String>,
    image: Option<String>,
    from: Option<usize>,
    to: Option<String>,
    file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Builder {
    pub name: String,
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub name: Option<String>,
    pub sha1: String,
}

/// What compiling must give, the decoded image as a DAT lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub sha1: String,
    pub crc32: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// A file of input `from`, or a folder of them when `path` ends in `/`,
    /// laid at `to` over the base's.
    Take {
        path: String,
        from: usize,
        to: String,
    },
    /// The base's file at `path`, its bytes now the payload's `file`.
    Replace { path: String, file: String },
    /// A new file at `path`, the payload's `file`.
    Add { path: String, file: String },
    /// The base's file at `path`, or its folder when `path` ends in `/`.
    Delete { path: String },
    /// The base's file at `path`, patched by the payload's delta `file`.
    Delta { path: String, file: String },
    /// The base's whole image, patched by the payload's delta `file`.
    Image { file: String },
}

#[derive(Debug, Clone)]
pub struct Recipe {
    pub name: String,
    pub platform: String,
    pub notes: Option<String>,
    pub builder: Option<Builder>,
    pub inputs: Vec<Input>,
    pub ops: Vec<Op>,
    pub output: Option<Output>,
    /// Where the files it carries are: the folder named as the recipe,
    /// beside it.
    pub payload: Option<PathBuf>,
}

fn bad(message: impl Into<String>) -> Error {
    Error::Recipe(message.into())
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A path in a platform's file tree, or in a recipe's payload folder:
/// `/`-separated names, none empty, `.` or `..`, nor holding `\\` or `:`,
/// so that it never leaves the folder it is joined to; a folder's ends in
/// `/`.
pub(crate) fn check_path(path: &str) -> Result<()> {
    let names = path.strip_suffix('/').unwrap_or(path);
    if names.is_empty()
        || names.split('/').any(|name| {
            name.is_empty() || name == "." || name == ".." || name.contains(['\\', ':'])
        })
    {
        return Err(bad(format!("bad path \"{path}\"")));
    }
    Ok(())
}

impl Op {
    fn parse(raw: RawOp, inputs: usize) -> Result<Op> {
        let verbs = [
            ("take", &raw.take),
            ("replace", &raw.replace),
            ("add", &raw.add),
            ("delete", &raw.delete),
            ("delta", &raw.delta),
            ("image", &raw.image),
        ];
        let named: Vec<_> = verbs.iter().filter(|(_, v)| v.is_some()).collect();
        let [(verb, Some(target))] = named[..] else {
            return Err(bad(
                "an op names one of take, replace, add, delete, delta or image",
            ));
        };
        let (verb, target) = (*verb, target.clone());
        // what each op takes besides its target
        let allowed: &[&str] = match verb {
            "take" => &["from", "to"],
            "replace" | "add" => &["file"],
            "delete" => &[],
            "delta" => &["file"],
            _ => &[],
        };
        for (key, given) in [
            ("from", raw.from.is_some()),
            ("to", raw.to.is_some()),
            ("file", raw.file.is_some()),
        ] {
            if given && !allowed.contains(&key) {
                return Err(bad(format!("{verb} takes no {key}")));
            }
        }
        if verb != "image" {
            check_path(&target)?;
        }
        // only a take or a delete names a folder
        if matches!(verb, "replace" | "add" | "delta") && target.ends_with('/') {
            return Err(bad(format!("{verb} \"{target}\": a file, not a folder")));
        }
        let file = || {
            let file = raw
                .file
                .clone()
                .ok_or_else(|| bad(format!("{verb} needs a file")))?;
            // a payload file is joined to the payload folder: it stays in it
            check_path(&file)?;
            Ok::<_, Error>(file)
        };
        Ok(match verb {
            "take" => {
                let from = raw.from.ok_or_else(|| bad("take needs from"))?;
                if from >= inputs {
                    return Err(bad(format!("take from input {from}, of {inputs}")));
                }
                let to = raw.to.unwrap_or_else(|| target.clone());
                check_path(&to)?;
                if to.ends_with('/') != target.ends_with('/') {
                    return Err(bad(format!(
                        "take \"{target}\" to \"{to}\": a folder goes to a folder"
                    )));
                }
                Op::Take {
                    path: target,
                    from,
                    to,
                }
            }
            "replace" => Op::Replace {
                path: target,
                file: file()?,
            },
            "add" => Op::Add {
                path: target,
                file: file()?,
            },
            "delete" => Op::Delete { path: target },
            "delta" => Op::Delta {
                path: target,
                file: file()?,
            },
            _ => {
                check_path(&target)?;
                Op::Image { file: target }
            }
        })
    }

    fn raw(&self) -> RawOp {
        let mut raw = RawOp::default();
        match self.clone() {
            Op::Take { path, from, to } => {
                raw.to = (to != path).then_some(to);
                (raw.take, raw.from) = (Some(path), Some(from));
            }
            Op::Replace { path, file } => (raw.replace, raw.file) = (Some(path), Some(file)),
            Op::Add { path, file } => (raw.add, raw.file) = (Some(path), Some(file)),
            Op::Delete { path } => raw.delete = Some(path),
            Op::Delta { path, file } => (raw.delta, raw.file) = (Some(path), Some(file)),
            Op::Image { file } => raw.image = Some(file),
        }
        raw
    }
}

impl Recipe {
    /// The TOML [`Recipe::parse`] reads this from.
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string(&Raw {
            version: VERSION,
            name: self.name.clone(),
            platform: self.platform.clone(),
            notes: self.notes.clone(),
            builder: self.builder.clone(),
            inputs: self.inputs.clone(),
            ops: self.ops.iter().map(Op::raw).collect(),
            output: self.output.clone(),
        })
        .map_err(|e| bad(e.to_string()))
    }

    /// The recipe `text`, its payload files, if any, in `payload`.
    pub fn parse(text: &str, payload: Option<PathBuf>) -> Result<Recipe> {
        let raw: Raw = toml::from_str(text).map_err(|e| bad(e.to_string()))?;
        if raw.version != VERSION {
            return Err(bad(format!(
                "version {}, this reads {VERSION}",
                raw.version
            )));
        }
        if raw.inputs.is_empty() {
            return Err(bad("no inputs"));
        }
        for input in &raw.inputs {
            if !is_hex(&input.sha1, 40) {
                return Err(bad(format!("bad sha1 \"{}\"", input.sha1)));
            }
        }
        if let Some(output) = &raw.output {
            if raw.builder.is_none() {
                return Err(bad("an output needs the builder that gives it"));
            }
            if !is_hex(&output.sha1, 40) || output.crc32.as_ref().is_some_and(|crc| !is_hex(crc, 8))
            {
                return Err(bad("bad output hashes"));
            }
        }
        let inputs = raw.inputs.len();
        Ok(Recipe {
            name: raw.name,
            platform: raw.platform,
            notes: raw.notes,
            builder: raw.builder,
            inputs: raw.inputs,
            ops: raw
                .ops
                .into_iter()
                .map(|op| Op::parse(op, inputs))
                .collect::<Result<_>>()?,
            output: raw.output,
            payload,
        })
    }

    /// The recipe at `path`, its payload the folder of its stem beside it.
    pub fn open(path: &Path) -> Result<Recipe> {
        let text = std::fs::read_to_string(path)?;
        let payload = path.with_extension("");
        Recipe::parse(&text, payload.is_dir().then_some(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA1: &str = "4e36c95718dbb7452e334c6f74757b3f953ec9a8";

    fn parse(rest: &str) -> Result<Recipe> {
        Recipe::parse(
            &format!(
                "version = 1\nname = \"Game (Undub)\"\nplatform = \"3ds\"\n\
                 [[inputs]]\nsha1 = \"{SHA1}\"\n[[inputs]]\nsha1 = \"{SHA1}\"\n{rest}"
            ),
            None,
        )
    }

    #[test]
    fn ops_read_as_their_first_key_says() {
        let recipe = parse(
            "[[ops]]\ntake = \"romfs/jp/\"\nfrom = 1\nto = \"romfs/en/\"\n\
             [[ops]]\ntake = \"romfs/a\"\nfrom = 1\n\
             [[ops]]\ndelete = \"romfs/b\"\n\
             [[ops]]\ndelta = \"romfs/c\"\nfile = \"c.flux\"",
        )
        .unwrap();
        assert_eq!(
            recipe.ops,
            [
                Op::Take {
                    path: "romfs/jp/".into(),
                    from: 1,
                    to: "romfs/en/".into()
                },
                Op::Take {
                    path: "romfs/a".into(),
                    from: 1,
                    to: "romfs/a".into()
                },
                Op::Delete {
                    path: "romfs/b".into()
                },
                Op::Delta {
                    path: "romfs/c".into(),
                    file: "c.flux".into()
                },
            ]
        );
        // and are written back so
        let again = Recipe::parse(&recipe.to_toml().unwrap(), None).unwrap();
        assert_eq!(again.ops, recipe.ops);
    }

    #[test]
    fn bad_recipes_are_refused() {
        for rest in [
            "[[ops]]\ntake = \"romfs/a\"",
            "[[ops]]\ntake = \"romfs/a\"\nfrom = 2",
            "[[ops]]\ntake = \"romfs/a/\"\nfrom = 1\nto = \"romfs/b\"",
            "[[ops]]\ntake = \"romfs/../a\"\nfrom = 1",
            "[[ops]]\ntake = \"romfs/a\"\ndelete = \"romfs/b\"\nfrom = 1",
            "[[ops]]\ndelete = \"romfs/a\"\nfile = \"x\"",
            "[[ops]]\ndelta = \"romfs/a\"\nfile = \"x\"\nformat = \"ips\"",
            "[[ops]]\nmove = \"romfs/a\"",
            "[[ops]]\nadd = \"romfs/new/\"\nfile = \"x\"",
            "[[ops]]\nreplace = \"romfs/a/\"\nfile = \"x\"",
            // payload files stay in the payload folder
            "[[ops]]\nreplace = \"romfs/a\"\nfile = \"../secret.bin\"",
            "[[ops]]\nadd = \"romfs/a\"\nfile = \"/etc/passwd\"",
            "[[ops]]\ndelta = \"romfs/a\"\nfile = \"x/../../y\"",
            "[[ops]]\nimage = \"C:/secret.bin\"",
            "[[ops]]\nadd = \"romfs/a\"\nfile = \"..\\\\secret.bin\"",
            "[output]\nsha1 = \"4e36c95718dbb7452e334c6f74757b3f953ec9a8\"",
            "unknown = 1",
        ] {
            assert!(parse(rest).is_err(), "{rest}");
        }
        assert!(
            Recipe::parse(
                "version = 2\nname = \"\"\nplatform = \"3ds\"\ninputs = []",
                None
            )
            .is_err()
        );
    }
}
