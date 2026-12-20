// SPDX-License-Identifier: GPL-3.0-or-later
fn alloy(args: &[String], options: &Options) -> bool {
    if args.len() == 4 {
        return false;
    }
    let input = Path::new(&args[1]);
    let output = Path::new(&args[2]);
    let store = Path::new(".ore-store");
    let recipe = alloy::Recipe::open(Path::new(&args[4])).unwrap();
    let paths: Vec<_> = args[5..].iter().map(Path::new).collect();
    if args[3] == "rebuild" {
        alloy::compile(&recipe, &paths, input, &mut |_| {}).unwrap();
    } else {
        let mut sources = alloy::Sources {
            inputs: vec![],
            payload: recipe.payload.clone(),
        };
        let mut lens = vec![];
        for path in paths {
            let file = std::fs::File::open(path).unwrap();
            lens.push(file.metadata().unwrap().len());
            sources.inputs.push(Box::new(std::io::BufReader::new(file)));
        }
        let layout = alloy::layout(&recipe, &mut sources, &lens, &mut |_| {}).unwrap();
        let mut batch = ore_rs::StoreBatch::open(store, options).unwrap();
        batch
            .compress_source(
                &mut alloy::Image::new(&layout, sources),
                input.file_name().unwrap().to_str().unwrap(),
                output,
                options,
                &|size, crc32, sha1| {
                    let hashes = alloy::Hashes {
                        size,
                        crc32: format!("{crc32:08x}"),
                        sha1: sha1.iter().map(|b| format!("{b:02x}")).collect(),
                    };
                    alloy::check_output(&recipe, &hashes)
                        .map_err(|e| ore_rs::Error::Corrupt(e.to_string()))
                },
                &mut |_| {},
            )
            .unwrap();
        batch.commit(&mut |_| {}).unwrap();
        return true;
    }
    false
}
