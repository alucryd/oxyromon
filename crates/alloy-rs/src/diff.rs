//! A recipe worked out from a mod: its files matched against the inputs' by
//! hash, so that it carries only what no input has.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::recipe::{Input, Output, check_path};
use crate::tree::{Data, Tree};
use crate::{
    Error, Extent, Layout, Op, Options, Recipe, Result, Sources, WithTrees, ctr, delta, fst, hac,
    iso9660, layout, nds, psv, wii, wup,
};

fn unsupported(message: impl Into<String>) -> Error {
    Error::Unsupported(message.into())
}

/// Write to `output` the recipe that makes `modded`'s files from `inputs`,
/// the first its base, its payload in the folder of its stem beside it.
/// `modded` is an image, or a LayeredFS folder laid over the base's files.
/// The recipe is built, but not written out, before it is saved: one its
/// builder refuses is an error, and what it gives is its `[output]`. Neither it nor its folder may exist.
/// `progress` is called with the bytes read.
pub fn diff(
    platform: &str,
    inputs: &[&Path],
    modded: &Path,
    output: &Path,
    options: Options,
    progress: &mut dyn FnMut(u64),
) -> Result<Recipe> {
    let stem = |path: &Path| Some(path.file_stem()?.to_string_lossy().into_owned());
    let mut recipe = Recipe {
        name: stem(output).unwrap_or_default(),
        platform: platform.into(),
        notes: None,
        builder: None,
        inputs: Vec::new(),
        ops: Vec::new(),
        output: None,
        payload: None,
    };
    let builder = crate::builder(&recipe)?;
    let payload = output.with_extension("");
    for path in [output, &payload] {
        if path.symlink_metadata().is_ok() {
            let message = format!("\"{}\" already exists", path.display());
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, message).into());
        }
    }

    let folder = modded.is_dir();
    let mut images = inputs.to_vec();
    if !folder {
        images.push(modded);
    }
    let (mut sources, mut lens) = crate::open(&images, folder.then(|| modded.into()))?;
    for (input, path) in inputs.iter().enumerate() {
        let whole = Extent::Input {
            input,
            offset: 0,
            len: lens[input],
        };
        let whole = Layout {
            extents: vec![whole],
        };
        recipe.inputs.push(Input {
            name: stem(path),
            sha1: layout::hex(&delta::hash(&mut sources, &whole, progress)?),
        });
    }

    fs::create_dir(&payload)?;
    let result = (|| {
        let mut work = |trees: &[Tree], sources: &mut Sources| {
            let (trees, wanted) = match folder {
                true => (trees, overlaid(&trees[0], platform, modded)?),
                false => (&trees[..inputs.len()], trees[inputs.len()].clone()),
            };
            let mut differ = Differ {
                sources,
                hashes: HashMap::new(),
                progress,
            };
            recipe.ops = differ.ops(trees, &wanted, &payload)?;
            Ok(())
        };
        let modded = (!folder).then_some(inputs.len());
        with_trees(
            &builder.name,
            platform,
            &mut sources,
            &lens,
            &options,
            modded,
            &mut work,
        )?;
        if recipe.ops.is_empty() {
            return Err(Error::WrongSource(
                "the mod has the same files as its base".into(),
            ));
        }
        // stays when it holds anything
        let _ = fs::remove_dir(&payload);
        recipe.builder = Some(builder);
        let mut recipe = Recipe::parse(
            &recipe.to_toml()?,
            payload.is_dir().then(|| payload.clone()),
        )?;
        sources.inputs.truncate(inputs.len());
        sources.payload = recipe.payload.clone();
        lens.truncate(inputs.len());
        let built = crate::layout_with_options(&recipe, &mut sources, &lens, progress, options)?;
        let hashes = layout::hashes(&built, &mut sources, |bytes| {
            progress(bytes.len() as u64);
            Ok(())
        })?;
        recipe.output = Some(Output {
            sha1: hashes.sha1,
            crc32: Some(hashes.crc32),
            size: Some(hashes.size),
        });
        File::create_new(output)?.write_all(recipe.to_toml()?.as_bytes())?;
        Ok(recipe)
    })();
    if result.is_err() {
        // ours: made by create_dir above
        let _ = fs::remove_dir_all(&payload);
    }
    result
}

/// `with` the files of each of `sources` as `builder` names them. `modded`
/// is the one that is a mod of the first.
fn with_trees(
    builder: &str,
    platform: &str,
    sources: &mut Sources,
    lens: &[u64],
    options: &Options,
    modded: Option<usize>,
    with: &mut WithTrees,
) -> Result<()> {
    let each = 0..lens.len();
    let trees: Vec<Tree> = match builder {
        "wii" => return wii::v1::trees(sources, lens, options.wii_keys, with),
        "wup" => return wup::v1::trees(sources, lens, options.wiiu_keys, with),
        "hac" => return hac::v1::trees(sources, lens, options.switch_keys, modded, with),
        "ctr" => each
            .map(|i| Ok(ctr::read_card(sources, i, lens[i])?.tree))
            .collect::<Result<_>>()?,
        "ntr" => each
            .map(|i| Ok(nds::read_card(sources, i, lens[i])?.tree))
            .collect::<Result<_>>()?,
        "gcm" => fst::trees(sources, lens, fst::Format::GameCube)?,
        "iso9660" => iso9660::v1::trees(sources, lens, platform)?,
        "psv" => psv::v1::trees(sources, lens)?,
        _ => return Err(unsupported(format!("diffing for builder \"{builder}\""))),
    };
    with(&trees, sources)
}

/// `base` with the files of the LayeredFS folder `dir` over its own. A
/// Switch's names them from the program's NCA, which is added.
fn overlaid(base: &Tree, platform: &str, dir: &Path) -> Result<Tree> {
    let mut files = Vec::new();
    list(dir, "", &mut files)?;
    let mut prefix = String::new();
    if platform == "switch" && !files.iter().any(|(path, _)| path.contains(".nca/")) {
        let mut programs = (base.dirs.iter())
            .filter_map(|dir| dir.strip_suffix("exefs"))
            .filter(|nca| nca.matches('/').count() == 1);
        prefix = match (programs.next(), programs.next()) {
            (Some(nca), None) => nca.into(),
            _ => {
                return Err(unsupported(
                    "not one program in the base: put the mod's folders in one named as their NCA",
                ));
            }
        };
    }
    let mut tree = base.clone();
    for (file, len) in files {
        tree.insert(format!("{prefix}{file}"), Data::Payload { file, len })?;
    }
    Ok(tree)
}

/// The files in `dir`, by their paths from the mod's folder, and their sizes.
fn list(dir: &Path, prefix: &str, files: &mut Vec<(String, u64)>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| unsupported(format!("non-UTF-8 name {name:?}")))?;
        let path = format!("{prefix}{name}");
        // a link is not followed: it could loop, or lead out of the folder
        let kind = entry.file_type()?;
        if kind.is_dir() {
            list(&entry.path(), &format!("{path}/"), files)?;
        } else if kind.is_file() {
            files.push((path, entry.metadata()?.len()));
        } else {
            return Err(unsupported(format!("\"{path}\" is not a plain file")));
        }
    }
    Ok(())
}

fn parent(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(dir, _)| dir)
}

struct Differ<'a, 'b> {
    sources: &'a mut Sources<'b>,
    hashes: HashMap<Data, [u8; 20]>,
    progress: &'a mut dyn FnMut(u64),
}

impl Differ<'_, '_> {
    fn sha1(&mut self, data: &Data) -> Result<[u8; 20]> {
        if let Some(&sha1) = self.hashes.get(data) {
            return Ok(sha1);
        }
        let sha1 = delta::hash(self.sources, &data.layout(), self.progress)?;
        self.hashes.insert(data.clone(), sha1);
        Ok(sha1)
    }

    fn same(&mut self, a: &Data, b: &Data) -> Result<bool> {
        Ok(a == b || (a.len() == b.len() && self.sha1(a)? == self.sha1(b)?))
    }

    /// How many of `changed` taking `source`'s folder `from` to `to` gives:
    /// none unless all it holds is in `wanted` too.
    fn covers(
        &mut self,
        source: &Tree,
        from: &str,
        wanted: &Tree,
        to: &str,
        changed: &HashSet<&str>,
    ) -> Result<usize> {
        let from = format!("{from}/");
        let (files, dirs) = source.under(&from);
        if (dirs.iter()).any(|dir| !wanted.dirs.contains(&format!("{to}/{dir}"))) {
            return Ok(0);
        }
        let mut count = 0;
        for (file, data) in files {
            let path = format!("{to}/{file}");
            match wanted.files.get(&path) {
                Some(other) if self.same(data, other)? => {
                    count += usize::from(changed.contains(path.as_str()))
                }
                _ => return Ok(0),
            }
        }
        Ok(count)
    }

    /// What makes `wanted` from the inputs' `trees`, the files it carries
    /// written in the folder `payload`. Each path is the work of one op, or
    /// of several that give it the same bytes, so that their order matters
    /// only for the deletes: first, as a file may become a folder.
    fn ops(&mut self, trees: &[Tree], wanted: &Tree, payload: &Path) -> Result<Vec<Op>> {
        let base = &trees[0];
        let kept = |path: &str| parent(path).is_none_or(|dir| wanted.dirs.contains(dir));
        let dirs = (base.dirs.iter())
            .filter(|dir| !wanted.dirs.contains(*dir) && kept(dir))
            .map(|dir| format!("{dir}/"));
        let files = (base.files.keys())
            .filter(|file| !wanted.files.contains_key(*file) && kept(file))
            .cloned();
        let mut ops: Vec<Op> = dirs.chain(files).map(|path| Op::Delete { path }).collect();

        let mut left = BTreeSet::new();
        for (path, data) in &wanted.files {
            let unchanged = match base.files.get(path) {
                Some(old) => self.same(old, data)?,
                None => false,
            };
            if !unchanged {
                // an image's own names, joined to the payload's folder below
                check_path(path)?;
                left.insert(path.as_str());
            }
        }
        let changed: HashSet<&str> = left.iter().copied().collect();

        // only a file as long as a changed one can be it
        let lens: HashSet<u64> = left.iter().map(|&path| wanted.files[path].len()).collect();
        let mut donors: HashMap<[u8; 20], Vec<(usize, &str)>> = HashMap::new();
        for (input, tree) in trees.iter().enumerate() {
            for (path, data) in &tree.files {
                if lens.contains(&data.len()) {
                    let sha1 = self.sha1(data)?;
                    donors.entry(sha1).or_default().push((input, path));
                }
            }
        }

        let mut covered = HashMap::new();
        let mut new = Vec::new();
        while let Some(path) = left.pop_first() {
            let Some(donors) = donors.get(&self.sha1(&wanted.files[path])?) else {
                new.push(path);
                continue;
            };
            // the folder giving the most, as high as names agree
            let mut best = (1, 0, "", "");
            for &(input, donor) in donors {
                let (mut from, mut to) = (donor, path);
                while let (Some((source, a)), Some((target, b))) =
                    (from.rsplit_once('/'), to.rsplit_once('/'))
                    && a == b
                {
                    let key = (input, source, target);
                    let count = match covered.get(&key) {
                        Some(&count) => count,
                        None => self.covers(&trees[input], source, wanted, target, &changed)?,
                    };
                    covered.insert(key, count);
                    if count == 0 {
                        break;
                    }
                    // a higher folder giving no more says no more
                    if count > best.0 {
                        best = (count, input, source, target);
                    }
                    (from, to) = (source, target);
                }
            }
            let (count, input, source, target) = best;
            if count > 1 {
                let from = format!("{source}/");
                for (file, _) in trees[input].under(&from).0 {
                    left.remove(format!("{target}/{file}").as_str());
                }
                ops.push(Op::Take {
                    path: from,
                    from: input,
                    to: format!("{target}/"),
                });
            } else {
                let &(from, donor) =
                    (donors.iter().find(|(_, donor)| *donor == path)).unwrap_or(&donors[0]);
                ops.push(Op::Take {
                    path: donor.into(),
                    from,
                    to: path.into(),
                });
            }
        }

        // beside the payload, where a whole file is renamed into place
        let scratch = tempfile::tempdir_in(payload)?;
        for path in new {
            ops.push(self.carry(
                path,
                base.files.get(path),
                &wanted.files[path],
                payload,
                &scratch,
            )?);
        }
        Ok(ops)
    }

    /// The op that carries `data`: a delta of `old` when it is smaller.
    fn carry(
        &mut self,
        path: &str,
        old: Option<&Data>,
        data: &Data,
        payload: &Path,
        scratch: &tempfile::TempDir,
    ) -> Result<Op> {
        let target = scratch.path().join("target");
        self.extract(data, &target)?;
        if let Some(old) = old
            && data.len() <= delta::output_limit(old.len())
        {
            let source = scratch.path().join("source");
            self.extract(old, &source)?;
            let file = format!("deltas/{path}.{}", delta::EXTENSION);
            let made = scratch.path().join("delta");
            delta::generate(&source, &target, &made, self.progress)?;
            if made.metadata()?.len() < data.len() {
                place(&made, &payload.join(&file))?;
                return Ok(Op::Delta {
                    path: path.into(),
                    file,
                });
            }
        }
        let file = format!("files/{path}");
        place(&target, &payload.join(&file))?;
        let path = path.into();
        Ok(match old {
            Some(_) => Op::Replace { path, file },
            None => Op::Add { path, file },
        })
    }

    fn extract(&mut self, data: &Data, to: &PathBuf) -> Result<()> {
        let mut file = File::create(to)?;
        self.sources.stream(&data.layout().extents, |bytes| {
            file.write_all(bytes)?;
            (self.progress)(bytes.len() as u64);
            Ok(())
        })
    }
}

fn place(from: &Path, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    Ok(fs::rename(from, to)?)
}
