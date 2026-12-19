use cwr::config::{self, Config, APP, VERSION};
use cwr::i18n::{self, Lang};
use cwr::{doctor, entry, hook, install, restore, selftest};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&argv));
}

fn run(argv: &[String]) -> i32 {
    let Some(cmd) = argv.first().map(|s| s.as_str()) else {
        print_help();
        return 0;
    };
    let rest = &argv[1..];
    if cmd == "hook" {
        return hook::run(); // fast path: no cleanup, no config parsing beyond the log
    }
    if matches!(cmd, "restore" | "list" | "forget") {
        entry::cleanup(Config::load().max_age_days);
    }
    match cmd {
        "restore" => restore::cmd_restore(rest),
        "auto" => restore::cmd_auto(),
        "resume" => match rest.first() {
            Some(k) => restore::cmd_resume(k),
            None => usage("resume KEY"),
        },
        "logon" => restore::cmd_logon(),
        "list" | "ls" => restore::cmd_list(rest),
        "forget" => restore::cmd_forget(rest),
        "import" => match rest.first() {
            Some(d) => restore::cmd_import(d),
            None => usage("import DIR"),
        },
        "install" => match install::parse_install(rest) {
            Ok(o) => report(install::install(&o)),
            Err(e) => usage(&e),
        },
        "uninstall" => {
            let purge = rest.iter().any(|a| a == "--purge");
            let dirs: Vec<String> = rest.windows(2).filter(|w| w[0] == "--config-dir").map(|w| w[1].clone()).collect();
            let scan = rest.iter().any(|a| a == "--scan");
            config::set_quiet(rest.iter().any(|a| a == "--quiet"));
            report(install::uninstall(purge, &dirs, scan))
        }
        "doctor" => doctor::run(),
        "selftest" => selftest::run(),
        "config" => cmd_config(rest),
        "version" | "--version" | "-V" => {
            println!("{APP} {VERSION}");
            0
        }
        "help" | "--help" | "-h" | "/?" => {
            print_help();
            0
        }
        other => usage(&format!("unknown command: {other}")),
    }
}

fn report(r: Result<(), String>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn usage(msg: &str) -> i32 {
    eprintln!("{msg}\nRun `{APP} help` for usage.");
    2
}

fn print_help() {
    if i18n::lang() == Lang::Ru {
        print!("{}", cwr::HELP_RU);
    } else {
        print!("{}", cwr::HELP_EN);
    }
}

fn cmd_config(rest: &[String]) -> i32 {
    let mut cfg = Config::load();
    match rest.first().map(|s| s.as_str()) {
        None | Some("get") => {
            println!("{}", serde_json::to_string_pretty(&cfg).unwrap_or_default());
            0
        }
        Some("path") => {
            println!("{}", config::config_path().display());
            0
        }
        Some("reset") => report(Config::default().save().map_err(|e| e.to_string())),
        Some("set") => {
            let (Some(k), Some(v)) = (rest.get(1), rest.get(2)) else { return usage("config set KEY VALUE") };
            match cfg.set_key(k, v) {
                Ok(()) => report(cfg.save().map_err(|e| e.to_string())),
                Err(e) => usage(&e),
            }
        }
        Some(other) => usage(&format!("config: unknown action {other}")),
    }
}
