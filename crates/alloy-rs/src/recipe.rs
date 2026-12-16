//! A recipe, as its TOML gives it: the games it is made from, by their DAT
//! hashes, and the ops that make it from their files.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{Error, Result};

/// The recipe format's version this crate reads.
pub const VERSION: u32 = 1;

#[derive(Debug, Deserialize)]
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
#[derive(Debug, Deserialize)]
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
    format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Builder {
    pub name: String,
    pub version: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub name: Option<String>,
    pub sha1: String,
}

/// What compiling must give, the decoded image as a DAT lists it.
#[derive(Debug, Clone, Deserialize)]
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
    /// The base's file at `path`, patched by the payload's `file`.
    Delta {
        path: String,
        file: String,
        format: String,
    },
    /// The base's whole image, patched by the payload's `file`.
    Image { file: String, format: String },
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

/// A path in a platform's file tree: `/`-separated names, none empty, `.` or
/// `..`, a folder's ending in `/`.
fn check_path(path: &str) -> Result<()> {
    let names = path.strip_suffix('/').unwrap_or(path);
    if names.is_empty()
        || names
            .split('/')
            .any(|name| name.is_empty() || name == "." || name == ".." || name.contains('\\'))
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
            "delta" => &["file", "format"],
            _ => &["format"],
        };
        for (key, given) in [
            ("from", raw.from.is_some()),
            ("to", raw.to.is_some()),
            ("file", raw.file.is_some()),
            ("format", raw.format.is_some()),
        ] {
            if given && !allowed.contains(&key) {
                return Err(bad(format!("{verb} takes no {key}")));
            }
        }
        if verb != "image" {
            check_path(&target)?;
        }
        let file = || {
            raw.file
                .clone()
                .ok_or_else(|| bad(format!("{verb} needs a file")))
        };
        let format = |formats: &[&str]| match &raw.format {
            Some(format) if formats.contains(&format.as_str()) => Ok(format.clone()),
            _ => Err(bad(format!(
                "{verb} needs a format: {}",
                formats.join(", ")
            ))),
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
                format: format(&["xdelta3", "bps"])?,
            },
            _ => Op::Image {
                file: target,
                format: format(&["xdelta3", "bps", "ips"])?,
            },
        })
    }
}

impl Recipe {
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

    /// The payload's `file`: a path within the payload folder.
    pub fn payload_path(&self, file: &str) -> Result<PathBuf> {
        check_path(file)?;
        let dir = self
            .payload
            .as_ref()
            .ok_or_else(|| bad(format!("\"{file}\": the recipe carries no files")))?;
        Ok(dir.join(file))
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
             [[ops]]\ndelta = \"romfs/c\"\nfile = \"c.xdelta\"\nformat = \"xdelta3\"",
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
                    file: "c.xdelta".into(),
                    format: "xdelta3".into()
                },
            ]
        );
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
