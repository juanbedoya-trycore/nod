//! `profile` sobre eventos construidos a mano: un perfil por cuenta, con tareas, tools, comandos y semanas.

use nod_collector::envelope::parse_envelope;
use nod_collector::profile::{build, week_start};
use nod_collector::store::{Filter, Store};
use serde_json::{json, Value};

/// Lunes 2026-10-12 00:00Z.
const MON: i64 = 1_791_763_200_000;
const DAY: i64 = 86_400_000;

fn envelope(run: &str, account: Option<Value>, events: Vec<Value>) -> Value {
    let mut source = json!({ "instance": "trycore-0001", "run": run, "host": "claude", "host_version": "2.1.304",
        "profile": "trycore", "privacy": "completo" });
    if let Some(a) = account {
        source["account"] = a;
    }
    json!({ "nod": 1, "source": source, "events": events })
}

fn ev(seq: i64, ts: i64, session: &str, task: Option<&str>, kind: &str, data: Value) -> Value {
    let mut e = json!({ "seq": seq, "ts": ts, "session": session, "type": kind, "data": data });
    if let Some(t) = task {
        e["task"] = json!(t);
    }
    if kind.starts_with("turn.") || kind.starts_with("tool.") {
        e["turn"] = json!(format!("{session}-t"));
    }
    e
}

#[allow(clippy::too_many_arguments)]
fn result(
    seq: i64,
    ts: i64,
    s: &str,
    task: &str,
    tool: &str,
    ms: u64,
    ok: bool,
    rejected: bool,
) -> Value {
    ev(
        seq,
        ts,
        s,
        Some(task),
        "tool.result",
        json!({ "tool_use_id": format!("u{seq}"), "tool": tool,
        "duration_ms": ms, "ok": ok, "rejected": rejected, "output_chars": 0 }),
    )
}

fn ana() -> Value {
    json!({ "email": "ana@trycore.com", "name": "Ana", "org": "Trycore" })
}

/// Ana, semana del 12: sesión s1 en EP-001 (bucle de 3 Bash, un Edit rechazado, /build:slice) y, el martes 20,
/// sesión s2 en EP-002 (abierta: sin session.end).
fn ana_runs() -> Vec<Value> {
    let t = MON + 9 * 3_600_000;
    let s1 = vec![
        ev(
            1,
            t,
            "s1",
            Some("EP-001"),
            "session.start",
            json!({ "interactive": true }),
        ),
        ev(
            2,
            t + 1000,
            "s1",
            Some("EP-001"),
            "command",
            json!({ "name": "/build:slice" }),
        ),
        ev(
            3,
            t + 2000,
            "s1",
            Some("EP-001"),
            "prompt.submit",
            json!({ "origin": "composer", "chars": 5 }),
        ),
        ev(
            4,
            t + 3000,
            "s1",
            Some("EP-001"),
            "turn.step",
            json!({ "index": 0, "tools": ["Bash"],
            "usage": { "input": 10, "output": 5, "cache_read": 80, "cache_write": 5 } }),
        ),
        result(5, t + 4000, "s1", "EP-001", "Bash", 100, false, false),
        result(6, t + 5000, "s1", "EP-001", "Bash", 300, false, false),
        result(7, t + 6000, "s1", "EP-001", "Bash", 200, false, false),
        result(8, t + 7000, "s1", "EP-001", "Edit", 50, false, true),
        result(9, t + 8000, "s1", "EP-001", "Read", 10, true, false),
        ev(
            10,
            t + 9000,
            "s1",
            Some("EP-001"),
            "turn.end",
            json!({ "outcome": "aborted", "duration_ms": 6000,
            "usage": { "input": 10, "output": 5, "cache_read": 80, "cache_write": 5 }, "steps": 1, "answer_chars": 0 }),
        ),
        ev(
            11,
            t + 10_000,
            "s1",
            Some("EP-001"),
            "session.end",
            json!({ "reason": "exit", "duration_ms": 600_000 }),
        ),
    ];
    let t2 = MON + 8 * DAY;
    let s2 = vec![
        ev(
            1,
            t2,
            "s2",
            Some("EP-002"),
            "command",
            json!({ "name": "/build:slice" }),
        ),
        ev(
            2,
            t2 + 1000,
            "s2",
            Some("EP-002"),
            "command",
            json!({ "name": "/build:bugfix" }),
        ),
        result(3, t2 + 2000, "s2", "EP-002", "Read", 30, true, false),
        ev(
            4,
            t2 + 3000,
            "s2",
            Some("EP-002"),
            "turn.end",
            json!({ "outcome": "answer", "duration_ms": 4000,
            "usage": { "input": 0, "output": 0, "cache_read": 0, "cache_write": 0 }, "steps": 0, "answer_chars": 0 }),
        ),
    ];
    vec![
        envelope("0000000a", Some(ana()), s1),
        envelope("0000000b", Some(ana()), s2),
    ]
}

fn store() -> Store {
    let mut st = Store::open_memory().unwrap();
    let mut envs = ana_runs();
    envs.push(envelope(
        "0000000c",
        Some(json!({ "email": "bea@trycore.com" })),
        vec![result(
            1,
            MON + 3_600_000,
            "s3",
            "EP-001",
            "Bash",
            5,
            true,
            false,
        )],
    ));
    envs.push(envelope(
        "0000000d",
        None,
        vec![result(
            1,
            MON + 7_200_000,
            "s4",
            "X",
            "Grep",
            5,
            true,
            false,
        )],
    ));
    for env in envs {
        st.insert(&parse_envelope(&env).expect("sobre válido"), 0)
            .unwrap();
    }
    st
}

#[test]
fn un_perfil_por_cuenta_y_sin_cuenta_al_final() {
    let p = build(&store().events(&Filter::default()).unwrap());
    let who: Vec<_> = p
        .profiles
        .iter()
        .map(|p| p.account.as_ref().and_then(|a| a.email.clone()))
        .collect();
    assert_eq!(
        who,
        vec![
            Some("ana@trycore.com".into()),
            Some("bea@trycore.com".into()),
            None
        ]
    );
    let ana = &p.profiles[0];
    assert_eq!(
        ana.account.as_ref().unwrap().org.as_deref(),
        Some("Trycore")
    );
    assert_eq!(ana.hosts, vec!["claude/2.1.304"]);
    assert_eq!(ana.summary.sessions, 2);
    // Solo s1 está cerrada.
    assert_eq!((ana.session_ms, ana.sessions_closed), (600_000, 1));
    assert_eq!(ana.summary.time.agent_ms, 10_000);
}

#[test]
fn tareas_herramientas_y_comandos() {
    let st = store();
    let f = Filter {
        account: Some("ana@trycore.com".into()),
        ..Default::default()
    };
    let p = build(&st.events(&f).unwrap());
    assert_eq!(p.profiles.len(), 1);
    let ana = &p.profiles[0];

    // De la última tarea a la primera.
    let tasks: Vec<_> = ana
        .tasks
        .iter()
        .map(|t| (t.task.as_deref(), t.agent_ms, t.loops, t.aborted))
        .collect();
    assert_eq!(
        tasks,
        vec![(Some("EP-002"), 4000, 0, 0), (Some("EP-001"), 6000, 1, 1)]
    );

    // Bash: 3 fallos, bucle; Edit: rechazado (no es fallo); Read: 2 usos sin fallos.
    let bash = &ana.tools[0];
    assert_eq!(bash.tool, "Bash");
    assert_eq!(
        (bash.uses, bash.failures, bash.rejected, bash.loops),
        (3, 3, 0, 1)
    );
    assert_eq!((bash.p50_ms, bash.p95_ms), (200, 300));
    assert!((bash.failure_rate - 1.0).abs() < 1e-9);
    let order: Vec<_> = ana.tools.iter().map(|t| t.tool.as_str()).collect();
    assert_eq!(order, vec!["Bash", "Read", "Edit"]);
    let edit = ana.tools.iter().find(|t| t.tool == "Edit").unwrap();
    assert_eq!((edit.uses, edit.failures, edit.rejected), (1, 0, 1));

    let cmds: Vec<_> = ana
        .commands
        .iter()
        .map(|c| (c.name.as_str(), c.count))
        .collect();
    assert_eq!(cmds, vec![("/build:slice", 2), ("/build:bugfix", 1)]);
}

#[test]
fn semanas_de_lunes_a_lunes() {
    assert_eq!(week_start(MON), MON);
    assert_eq!(week_start(MON + 6 * DAY + DAY - 1), MON);
    assert_eq!(week_start(MON + 7 * DAY), MON + 7 * DAY);
    assert_eq!(week_start(MON - 1), MON - 7 * DAY);

    let f = Filter {
        account: Some("ana@trycore.com".into()),
        ..Default::default()
    };
    let ana = &build(&store().events(&f).unwrap()).profiles[0];
    let w: Vec<_> = ana
        .weeks
        .iter()
        .map(|w| {
            (
                w.week_start,
                w.sessions,
                w.session_ms,
                w.tool_uses,
                w.tool_failures,
                w.aborted,
            )
        })
        .collect();
    assert_eq!(
        w,
        vec![(MON, 1, 600_000, 5, 3, 1), (MON + 7 * DAY, 1, 0, 1, 0, 0)]
    );
}

#[test]
fn la_cuenta_sobrevive_al_reabrir_y_una_db_antigua_se_lee_sin_ella() {
    let dir = std::env::temp_dir().join(format!("nod-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("nod.db");
    {
        let mut st = Store::open(&path).unwrap();
        for env in ana_runs() {
            st.insert(&parse_envelope(&env).unwrap(), 0).unwrap();
        }
    }
    let st = Store::open_read_only(&path).unwrap().unwrap();
    let evs = st.events(&Filter::default()).unwrap();
    assert!(evs
        .iter()
        .all(|e| e.account.as_ref().and_then(|a| a.email.as_deref()) == Some("ana@trycore.com")));
    assert!(evs
        .iter()
        .all(|e| e.host_version.as_deref() == Some("2.1.304")));

    // Base de datos de antes de `sources`: se lee en solo lectura, sin crear la tabla y sin cuenta.
    let old = dir.join("antigua.db");
    {
        let mut st = Store::open(&old).unwrap();
        st.insert(&parse_envelope(&ana_runs()[0]).unwrap(), 0)
            .unwrap();
    }
    rusqlite::Connection::open(&old)
        .unwrap()
        .execute_batch("DROP TABLE sources;")
        .unwrap();
    let st = Store::open_read_only(&old).unwrap().unwrap();
    let evs = st.events(&Filter::default()).unwrap();
    assert_eq!(evs.len(), 11);
    assert!(evs.iter().all(|e| e.account.is_none()));
    let p = build(&evs);
    assert_eq!(p.profiles.len(), 1);
    assert!(p.profiles[0].account.is_none());
    let tables: i64 = rusqlite::Connection::open(&old)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'sources'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cuenta_que_no_es_objeto_invalida_el_sobre() {
    let mut env = envelope("0000000e", None, vec![]);
    env["source"]["account"] = json!("ana@trycore.com");
    assert!(parse_envelope(&env).is_err());
}

#[test]
fn json_estable() {
    let p = build(&store().events(&Filter::default()).unwrap());
    let v = serde_json::to_value(&p).unwrap();
    let keys: Vec<_> = v["profiles"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    // serde_json ordena las claves del Value: se comprueba el conjunto, el orden lo fija la estructura.
    let mut want = vec![
        "account",
        "instances",
        "hosts",
        "profiles",
        "privacy",
        "summary",
        "session_ms",
        "sessions_closed",
        "tasks",
        "tools",
        "commands",
        "weeks",
    ];
    want.sort();
    assert_eq!(keys, want);
    let out = nod_collector::profile::render(&p);
    assert!(out.starts_with("Perfil de Ana <ana@trycore.com> · Trycore\n"));
    assert!(out.contains("no se envía a ningún sitio"));
}
