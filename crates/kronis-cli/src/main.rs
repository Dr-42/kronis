use std::path::{Path, PathBuf};
use std::process::ExitCode;

use kronis_ai::{cluster_windows, extract_windows, load_events_from_dir, WindowConfig};
use kronis_core::importer::import_time_scheduler_dir;
use kronis_core::KronisDb;
use kronis_sync::{load_or_generate_signing_key, pubkey_fingerprint, pubkey_hex, pull_from_peer};
use kronis_telemetry_hub::{run_hub, HubConfig, DEFAULT_HUB_ADDR};

fn print_usage() {
    eprintln!(
        "kronis CLI\n\
         \n\
         USAGE:\n\
         \tkronis hub [--addr <host:port>] [--data-dir <dir>] [--require-signature]\n\
         \tkronis init <db_path> [--owner <owner>] [--space <space>]\n\
         \tkronis import-legacy <data_dir> <db_path> [--owner <owner>] [--space <space>]\n\
         \tkronis status <db_path> [--space <space>]\n\
         \tkronis cluster <jsonl_dir> [threshold]\n\
         \tkronis sync <peer_addr> <space> <db_path> [--key <node.key>] [--since <db_version>]"
    );
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        return ExitCode::SUCCESS;
    }

    let result = match args[0].as_str() {
        "hub" => cmd_hub(&args[1..]).await,
        "init" => cmd_init(&args[1..]),
        "import-legacy" => cmd_import_legacy(&args[1..]),
        "status" => cmd_status(&args[1..]),
        "cluster" => cmd_cluster(&args[1..]),
        "sync" => cmd_sync(&args[1..]).await,
        other => Err(format!("unknown subcommand: {other}")),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn take_flag_value(args: &[String], flag: &str) -> Result<Option<String>, String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            let val = args
                .get(i + 1)
                .ok_or_else(|| format!("missing value for {flag}"))?;
            return Ok(Some(val.clone()));
        }
        i += 1;
    }
    Ok(None)
}

fn positional_args(args: &[String], flags_with_values: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if flags_with_values.contains(&a.as_str()) {
            i += 2;
            continue;
        }
        if a.starts_with("--") {
            i += 1;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

async fn cmd_hub(args: &[String]) -> Result<(), String> {
    let bind_addr = take_flag_value(args, "--addr")?
        .or_else(|| std::env::var("KRONIS_HUB_ADDR").ok())
        .unwrap_or_else(|| DEFAULT_HUB_ADDR.to_string());
    let data_dir = take_flag_value(args, "--data-dir")?
        .or_else(|| std::env::var("KRONIS_HUB_DATA_DIR").ok())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let require_signature = args.iter().any(|a| a == "--require-signature")
        || std::env::var("KRONIS_HUB_REQUIRE_SIG")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

    eprintln!(
        "kronis hub listening on {} (data_dir={}, require_signature={})",
        bind_addr,
        data_dir.display(),
        require_signature
    );

    run_hub(HubConfig {
        bind_addr,
        data_dir,
        require_signature,
    })
    .await
    .map_err(|e| e.to_string())
}

fn cmd_init(args: &[String]) -> Result<(), String> {
    let pos = positional_args(args, &["--owner", "--space"]);
    let db_path = pos
        .first()
        .ok_or_else(|| "usage: kronis init <db_path>".to_string())?;
    let owner = take_flag_value(args, "--owner")?.unwrap_or_else(|| "local".to_string());
    let space = take_flag_value(args, "--space")?.unwrap_or_else(|| "private".to_string());

    let db = KronisDb::open(Path::new(db_path)).map_err(|e| e.to_string())?;
    db.seed_day_one(&owner, &space).map_err(|e| e.to_string())?;

    let summary = serde_json::json!({
        "db_path": db_path,
        "owner": owner,
        "space": space,
        "crsqlite_loaded": db.is_crsqlite_loaded(),
        "activity_types": db.list_nodes_by_kind("ActivityType", &space).map_err(|e| e.to_string())?.len(),
        "registry_entries": db.list_registry_entries(&space).map_err(|e| e.to_string())?.len(),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_import_legacy(args: &[String]) -> Result<(), String> {
    let pos = positional_args(args, &["--owner", "--space"]);
    if pos.len() < 2 {
        return Err("usage: kronis import-legacy <data_dir> <db_path>".to_string());
    }
    let data_dir = Path::new(&pos[0]);
    let db_path = Path::new(&pos[1]);
    let owner = take_flag_value(args, "--owner")?.unwrap_or_else(|| "local".to_string());
    let space = take_flag_value(args, "--space")?.unwrap_or_else(|| "private".to_string());

    let db = KronisDb::open(db_path).map_err(|e| e.to_string())?;
    db.seed_day_one(&owner, &space).map_err(|e| e.to_string())?;
    let report =
        import_time_scheduler_dir(&db, data_dir, &owner, &space).map_err(|e| e.to_string())?;

    let out = serde_json::json!({
        "data_dir": pos[0],
        "db_path": pos[1],
        "block_types_imported": report.block_types_imported,
        "time_blocks_imported": report.time_blocks_imported,
        "midnight_stitches": report.midnight_stitches,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_status(args: &[String]) -> Result<(), String> {
    let pos = positional_args(args, &["--space"]);
    let db_path = pos
        .first()
        .ok_or_else(|| "usage: kronis status <db_path>".to_string())?;
    let space = take_flag_value(args, "--space")?.unwrap_or_else(|| "private".to_string());

    let db = KronisDb::open(Path::new(db_path)).map_err(|e| e.to_string())?;
    let node_count: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM nodes WHERE space = ?1 AND deleted = 0",
            [&space],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let edge_count: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM edges WHERE space = ?1 AND deleted = 0",
            [&space],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let registry_count = db
        .list_registry_entries(&space)
        .map_err(|e| e.to_string())?
        .len();
    let db_version = db.db_version().ok();
    let active = db.active_timeblock(&space).map_err(|e| e.to_string())?;

    let out = serde_json::json!({
        "db_path": db_path,
        "space": space,
        "crsqlite_loaded": db.is_crsqlite_loaded(),
        "db_version": db_version,
        "nodes": node_count,
        "edges": edge_count,
        "type_registry": registry_count,
        "active_timeblock": active,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_cluster(args: &[String]) -> Result<(), String> {
    let pos = positional_args(args, &[]);
    let jsonl_dir = pos
        .first()
        .ok_or_else(|| "usage: kronis cluster <jsonl_dir> [threshold]".to_string())?;
    let threshold: f64 = match pos.get(1) {
        Some(raw) => raw
            .parse::<f64>()
            .map_err(|e| format!("invalid threshold '{raw}': {e}"))?,
        None => 1.5,
    };

    let events = load_events_from_dir(Path::new(jsonl_dir)).map_err(|e| e.to_string())?;
    let windows =
        extract_windows(&events, &WindowConfig::default()).map_err(|e| e.to_string())?;
    let result = cluster_windows(&windows, threshold, 1).map_err(|e| e.to_string())?;

    let out = serde_json::json!({
        "jsonl_dir": jsonl_dir,
        "threshold": threshold,
        "events_loaded": events.len(),
        "windows": windows.len(),
        "clusters": result.clusters,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
    );
    Ok(())
}

async fn cmd_sync(args: &[String]) -> Result<(), String> {
    let pos = positional_args(args, &["--key", "--since"]);
    if pos.len() < 3 {
        return Err(
            "usage: kronis sync <peer_addr> <space> <db_path> [--key <node.key>] [--since <db_version>]"
                .to_string(),
        );
    }
    let addr: std::net::SocketAddr = pos[0]
        .parse()
        .map_err(|e| format!("invalid peer_addr '{}': {e}", pos[0]))?;
    let space = &pos[1];
    let db_path = Path::new(&pos[2]);
    let key_path = take_flag_value(args, "--key")?
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("node.key"));
    let since: i64 = match take_flag_value(args, "--since")? {
        Some(raw) => raw
            .parse::<i64>()
            .map_err(|e| format!("invalid --since '{raw}': {e}"))?,
        None => 0,
    };

    let signing_key = load_or_generate_signing_key(&key_path).map_err(|e| e.to_string())?;
    let mut db = KronisDb::open(db_path).map_err(|e| e.to_string())?;
    let res = pull_from_peer(addr, space, since, &signing_key, &mut db, None)
        .await
        .map_err(|e| e.to_string())?;

    let out = serde_json::json!({
        "local_pubkey": pubkey_hex(&signing_key.verifying_key()),
        "local_fingerprint": pubkey_fingerprint(&signing_key.verifying_key()),
        "peer_pubkey": res.peer_pubkey,
        "space": space,
        "applied_changes": res.applied_changes,
        "max_db_version": res.max_db_version,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn cli_init_status_import_and_cluster_smoke() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("kronis_cli_smoke_{nanos}"));
        std::fs::create_dir_all(root.join("timeblocks")).expect("mkdir");
        std::fs::write(
            root.join("blocktypes.json"),
            r#"[{"id": 1, "name": "Study", "color": {"r": 100, "g": 100, "b": 255}}]"#,
        )
        .expect("write blocktypes");
        std::fs::write(
            root.join("timeblocks/2026-01-01.json"),
            r#"[{"start_time":"2026-01-01T21:00:00+05:30","end_time":"2026-01-01T22:00:00+05:30","block_type_id":1,"title":"Pathology"}]"#,
        )
        .expect("write blocks");

        let db_path = root.join("kronis.db");
        let db_str = db_path.to_string_lossy().into_owned();
        let data_str = root.to_string_lossy().into_owned();

        cmd_init(std::slice::from_ref(&db_str)).expect("init");
        cmd_import_legacy(&[data_str, db_str.clone()]).expect("import-legacy");
        cmd_status(&[db_str]).expect("status");

        let jsonl_dir = root.join("telemetry");
        std::fs::create_dir_all(&jsonl_dir).expect("mkdir telemetry");
        std::fs::write(
            jsonl_dir.join("19676.jsonl"),
            concat!(
                r#"{"schema":2,"device_id":"w1","owner_id":"dr42","events":["#,
                r#"{"ts_ms":1000,"kind":"accel","values":[0.0,0.0,9.8]},"#,
                r#"{"ts_ms":2000,"kind":"accel","values":[0.1,0.0,9.9]},"#,
                r#"{"ts_ms":3000,"kind":"heart_rate","values":[70.0]}"#,
                r#"]}"#,
                "\n"
            ),
        )
        .expect("write jsonl");
        cmd_cluster(&[jsonl_dir.to_string_lossy().into_owned(), "1.5".to_string()])
            .expect("cluster");

        let _ = std::fs::remove_dir_all(root);
    }
}
