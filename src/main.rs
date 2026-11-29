mod error;
mod paths;
mod seed;
mod storage;
use std::{io::Read, process::ExitCode};
fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lke: {e}");
            ExitCode::from(2)
        }
    }
}
fn run(mut a: impl Iterator<Item = String>) -> Result<(), error::LkeError> {
    match a.next().as_deref() {
        Some("validate-seeds") => {
            let r = seed::validate_embedded()?;
            println!(
                "PASS {} catalog, {} skills, {} sources",
                r.catalog_topics, r.starter_skills, r.sources
            );
            Ok(())
        }
        Some("init") => {
            let r = storage::init(&paths::DataPaths::resolve()?)?;
            println!("initialized {}", r.db.display());
            if let Some(t) = r.token {
                println!("owner token (shown once): {t}");
            }
            Ok(())
        }
        Some("doctor") => {
            println!(
                "integrity: {}",
                storage::doctor(&paths::DataPaths::resolve()?)?
            );
            Ok(())
        }
        Some("project") => {
            let root = arg(&mut a, "directory")?;
            let name = a.next();
            let p = storage::project(&paths::DataPaths::resolve()?, &root, name.as_deref())?;
            println!("project={} scope={}", p.id, p.scope);
            Ok(())
        }
        Some("memory") => match a.next().as_deref() {
            Some("write") => {
                let mut b = Vec::new();
                std::io::stdin()
                    .lock()
                    .take(24 * 1024 + 1)
                    .read_to_end(&mut b)?;
                if b.len() > 24 * 1024 {
                    return Err(error::LkeError::Input("JSON exceeds 24 KiB".into()));
                }
                let i: storage::Write = serde_json::from_slice(&b)?;
                let m = storage::write(&paths::DataPaths::resolve()?, i)?;
                println!("{} revision {} {}", m.id, m.revision, m.state);
                Ok(())
            }
            Some("get") => {
                let s = arg(&mut a, "scope")?;
                let id = arg(&mut a, "node id")?;
                println!(
                    "{}",
                    serde_json::to_string(&storage::get(&paths::DataPaths::resolve()?, &s, &id)?)?
                );
                Ok(())
            }
            Some("search") => {
                let scope = arg(&mut a, "scope")?;
                let query = arg(&mut a, "query")?;
                let include_drafts = match a.next().as_deref() {
                    Some("--include-drafts") => true,
                    None => false,
                    Some(value) => {
                        return Err(error::LkeError::Input(format!(
                            "unexpected argument {value}"
                        )));
                    }
                };
                let results = storage::search(
                    &paths::DataPaths::resolve()?,
                    &scope,
                    &query,
                    include_drafts,
                    8,
                )?;
                println!("{}", serde_json::to_string(&results)?);
                Ok(())
            }
            _ => Err(error::LkeError::Input(
                "usage: lke memory <write|get>".into(),
            )),
        },
        Some("backup") => {
            let d = a.next();
            println!(
                "{}",
                storage::backup(&paths::DataPaths::resolve()?, d.as_deref())?.display()
            );
            Ok(())
        }
        _ => {
            println!(
                "lke init | doctor | project <directory> [name] | memory write < request.json | memory get <scope> <id> | backup | validate-seeds"
            );
            Ok(())
        }
    }
}
fn arg(a: &mut impl Iterator<Item = String>, n: &str) -> Result<String, error::LkeError> {
    a.next()
        .ok_or_else(|| error::LkeError::Input(format!("missing {n}")))
}
