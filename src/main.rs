mod seed;

use std::process::ExitCode;

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lke: {error}");
            ExitCode::from(2)
        }
    }
}

fn run(mut args: impl Iterator<Item = String>) -> Result<(), seed::SeedError> {
    match args.next().as_deref() {
        Some("validate-seeds") => {
            if let Some(extra) = args.next() {
                return Err(seed::SeedError::Invalid(format!(
                    "unexpected argument: {extra}"
                )));
            }
            let report = seed::validate_embedded()?;
            println!("seed validation: PASS");
            println!("catalog topics: {}", report.catalog_topics);
            println!("starter candidates: {}", report.starter_skills);
            println!("source records: {}", report.sources);
            println!("manifest sha256: {}", report.manifest_sha256);
            println!("activation: review required (no skills activated)");
            Ok(())
        }
        Some("--help" | "-h") | None => {
            println!(
                "Local Knowledge Engine (development bootstrap)\n\nUsage:\n  lke validate-seeds\n  lke --help\n\nNo network access or skill activation is performed."
            );
            Ok(())
        }
        Some(command) => Err(seed::SeedError::Invalid(format!(
            "unknown command `{command}`; try `lke --help`"
        ))),
    }
}
