//! `profile`: tus estadísticas, por cuenta, calculadas en esta máquina con los eventos que guarda el collector.
//!
//! Es la vista de la persona: lo mismo que mide `report`, pero agrupado por la cuenta del sobre
//! (`source.account`, §2) y con el detalle que sirve para verse a uno mismo: en qué tareas se fue el tiempo,
//! con qué herramientas se tropieza el agente y cómo evoluciona por semanas. Nada de esto sale de la máquina:
//! se calcula al consultarlo, sobre la misma base de datos en la que acaba lo que se envía.
//!
//! La salida `--json` es [`Profiles`], con los nombres y el orden de campos estables.

use crate::envelope::{Account, Event};
use crate::report::{metrics, Metrics};
use crate::time::{fmt_duration, fmt_utc};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const DAY_MS: i64 = 86_400_000;

/// Una tool vista desde sus `tool.result` (principal y subagentes), sus bucles y sus permisos.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct ToolStats {
    pub tool: String,
    /// `tool.result` de esta tool.
    pub uses: u64,
    /// `ok: false` sin `rejected`: falló la tool (una negativa del humano no es un fallo, como en los bucles).
    pub failures: u64,
    /// `rejected: true`: la persona dijo que no a lo que propuso el agente.
    pub rejected: u64,
    /// `failures / uses`.
    pub failure_rate: f64,
    /// Mediana y percentil 95 de `tool.result.duration_ms` (rango más cercano).
    pub p50_ms: u64,
    pub p95_ms: u64,
    /// Bucles (≥ 3 fallos seguidos, ver [`Metrics::loops`]) de esta tool.
    pub loops: u64,
    /// `permission.request` / negados por una persona (ver [`crate::report::ToolPermissions`]).
    pub asked: u64,
    pub denied: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskStats {
    /// `null`: eventos sin tarea.
    pub task: Option<String>,
    pub sessions: u64,
    pub agent_ms: u64,
    pub tokens_total: u64,
    pub cost_usd: Option<f64>,
    pub aborted: u64,
    pub loops: u64,
    /// Primer y último evento de la tarea: de cuándo a cuándo se trabajó en ella.
    pub first_ts: Option<i64>,
    pub last_ts: Option<i64>,
}

/// Semana UTC que empieza el lunes a las 00:00.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeekStats {
    pub week_start: i64,
    pub sessions: u64,
    pub agent_ms: u64,
    pub session_ms: u64,
    pub tokens_total: u64,
    pub composer_prompts: u64,
    pub tool_uses: u64,
    pub tool_failures: u64,
    pub aborted: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CommandCount {
    pub name: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profile {
    /// `null`: eventos de sobres sin cuenta (OpenCode, o recibidos antes de que el collector la guardara).
    pub account: Option<Account>,
    /// Desde dónde se trabajó: instancias de Nod, agentes (`host` o `host/host_version`), perfiles y privacidad.
    pub instances: Vec<String>,
    pub hosts: Vec<String>,
    pub profiles: Vec<String>,
    pub privacy: Vec<String>,
    /// Las métricas de `report` sobre todos los eventos de la cuenta.
    pub summary: Metrics,
    /// Tiempo de sesión: Σ `session.end.duration_ms`. Las sesiones aún abiertas no cuentan.
    pub session_ms: u64,
    /// Cuántas sesiones entran en `session_ms`.
    pub sessions_closed: u64,
    /// Tareas, de la última en la que se trabajó a la primera.
    pub tasks: Vec<TaskStats>,
    /// Tools, de la que más falla a la que menos (y a igualdad, la más usada primero).
    pub tools: Vec<ToolStats>,
    /// Comandos de barra (`command.name`), del más usado al menos.
    pub commands: Vec<CommandCount>,
    /// Semanas con actividad, de la más antigua a la más reciente.
    pub weeks: Vec<WeekStats>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profiles {
    pub profiles: Vec<Profile>,
}

/// Lunes 00:00 UTC de la semana de `ts` (el 1 de enero de 1970 fue jueves).
pub fn week_start(ts: i64) -> i64 {
    let day = ts.div_euclid(DAY_MS);
    (day - (day + 3).rem_euclid(7)) * DAY_MS
}

/// Percentil por rango más cercano sobre valores ya ordenados.
fn percentile(sorted: &[u64], p: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (p * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn session_time(events: &[&Event]) -> (u64, u64) {
    let ends: BTreeMap<&str, f64> = events
        .iter()
        .filter(|e| e.kind == "session.end")
        .filter_map(|e| e.num("duration_ms").map(|d| (e.session.as_str(), d)))
        .collect();
    let total = ends.values().map(|d| d.max(0.0).round() as u64).sum();
    (total, ends.len() as u64)
}

fn tool_results(events: &[&Event]) -> (u64, u64) {
    let mut uses = 0;
    let mut failures = 0;
    for e in events.iter().filter(|e| e.kind == "tool.result") {
        uses += 1;
        if e.bool("ok") == Some(false) && e.bool("rejected") != Some(true) {
            failures += 1;
        }
    }
    (uses, failures)
}

type ToolAcc = BTreeMap<String, (ToolStats, Vec<u64>)>;

fn tool_entry<'a>(by: &'a mut ToolAcc, tool: &str) -> &'a mut (ToolStats, Vec<u64>) {
    by.entry(tool.to_string()).or_insert_with(|| {
        (
            ToolStats {
                tool: tool.to_string(),
                ..Default::default()
            },
            Vec::new(),
        )
    })
}

fn tools(events: &[&Event], m: &Metrics) -> Vec<ToolStats> {
    let mut by = ToolAcc::new();
    for e in events.iter().filter(|e| e.kind == "tool.result") {
        let (t, durations) = tool_entry(&mut by, e.str("tool").unwrap_or("?"));
        t.uses += 1;
        if e.bool("rejected") == Some(true) {
            t.rejected += 1;
        } else if e.bool("ok") == Some(false) {
            t.failures += 1;
        }
        if let Some(d) = e.num("duration_ms") {
            durations.push(d.max(0.0).round() as u64);
        }
    }
    for l in &m.loops {
        tool_entry(&mut by, &l.tool).0.loops += 1;
    }
    for p in &m.permissions {
        let t = &mut tool_entry(&mut by, &p.tool).0;
        t.asked = p.asked;
        t.denied = p.denied;
    }
    let mut out: Vec<ToolStats> = by
        .into_values()
        .map(|(mut t, mut d)| {
            d.sort_unstable();
            t.p50_ms = percentile(&d, 0.50);
            t.p95_ms = percentile(&d, 0.95);
            t.failure_rate = if t.uses > 0 {
                t.failures as f64 / t.uses as f64
            } else {
                0.0
            };
            t
        })
        .collect();
    out.sort_by(|a, b| {
        (b.failures, b.uses)
            .cmp(&(a.failures, a.uses))
            .then_with(|| a.tool.cmp(&b.tool))
    });
    out
}

fn tasks(events: &[&Event]) -> Vec<TaskStats> {
    let mut by: BTreeMap<Option<&str>, Vec<&Event>> = BTreeMap::new();
    for e in events {
        by.entry(e.task.as_deref()).or_default().push(e);
    }
    let mut out: Vec<TaskStats> = by
        .into_iter()
        .map(|(task, evs)| {
            let m = metrics(&evs);
            TaskStats {
                task: task.map(String::from),
                sessions: m.sessions,
                agent_ms: m.time.agent_ms,
                tokens_total: m.tokens_total,
                cost_usd: m.cost_usd,
                aborted: m.turns.aborted,
                loops: m.loops.len() as u64,
                first_ts: m.first_ts,
                last_ts: m.last_ts,
            }
        })
        .collect();
    out.sort_by(|a, b| b.last_ts.cmp(&a.last_ts).then_with(|| a.task.cmp(&b.task)));
    out
}

fn weeks(events: &[&Event]) -> Vec<WeekStats> {
    let mut by: BTreeMap<i64, Vec<&Event>> = BTreeMap::new();
    for e in events {
        by.entry(week_start(e.ts)).or_default().push(e);
    }
    by.into_iter()
        .map(|(start, evs)| {
            let m = metrics(&evs);
            let (session_ms, _) = session_time(&evs);
            let (tool_uses, tool_failures) = tool_results(&evs);
            WeekStats {
                week_start: start,
                sessions: m.sessions,
                agent_ms: m.time.agent_ms,
                session_ms,
                tokens_total: m.tokens_total,
                composer_prompts: m.turns.composer_prompts,
                tool_uses,
                tool_failures,
                aborted: m.turns.aborted,
            }
        })
        .collect()
}

fn commands(events: &[&Event]) -> Vec<CommandCount> {
    let mut by: BTreeMap<&str, u64> = BTreeMap::new();
    for e in events.iter().filter(|e| e.kind == "command") {
        *by.entry(e.str("name").unwrap_or("?")).or_default() += 1;
    }
    let mut out: Vec<CommandCount> = by
        .into_iter()
        .map(|(name, count)| CommandCount {
            name: name.to_string(),
            count,
        })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    out
}

/// El perfil de un conjunto de eventos (de una misma cuenta), ordenados por tiempo como los da el almacén.
pub fn profile(account: Option<Account>, events: &[&Event]) -> Profile {
    let set = |f: &dyn Fn(&Event) -> String| -> Vec<String> {
        events
            .iter()
            .map(|e| f(e))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    let summary = metrics(events);
    let (session_ms, sessions_closed) = session_time(events);
    Profile {
        account,
        instances: set(&|e| e.instance.clone()),
        hosts: set(&|e| match &e.host_version {
            Some(v) => format!("{}/{v}", e.host),
            None => e.host.clone(),
        }),
        profiles: set(&|e| e.profile.clone()),
        privacy: set(&|e| e.privacy.clone()),
        tools: tools(events, &summary),
        tasks: tasks(events),
        commands: commands(events),
        weeks: weeks(events),
        session_ms,
        sessions_closed,
        summary,
    }
}

/// Un perfil por cuenta: primero las cuentas con email (por email), al final los eventos sin cuenta. Dos
/// sobres con el mismo email y distinto nombre u organización son la misma persona: se agrupa por email.
pub fn build(events: &[Event]) -> Profiles {
    let mut by: BTreeMap<(bool, Option<&str>), Vec<&Event>> = BTreeMap::new();
    for e in events {
        let email = e.account.as_ref().and_then(|a| a.email.as_deref());
        by.entry((email.is_none(), email)).or_default().push(e);
    }
    Profiles {
        profiles: by
            .into_values()
            .map(|evs| {
                // La cuenta más reciente con ese email: el nombre o la organización pueden haber cambiado.
                let account = evs.iter().rev().find_map(|e| e.account.clone());
                profile(account, &evs)
            })
            .collect(),
    }
}

fn pct(x: f64) -> String {
    format!("{:.1} %", x * 100.0)
}

fn date(ms: i64) -> String {
    fmt_utc(ms)[..10].to_string()
}

fn render_one(out: &mut String, p: &Profile) {
    let who = match &p.account {
        Some(a) => {
            let mut s = a.email.clone().unwrap_or_else(|| "(sin email)".into());
            if let Some(n) = &a.name {
                s = format!("{n} <{s}>");
            }
            if let Some(o) = &a.org {
                s.push_str(&format!(" · {o}"));
            }
            s
        }
        None => "(sin cuenta)".into(),
    };
    let m = &p.summary;
    let row = |out: &mut String, k: &str, v: String| {
        let _ = writeln!(out, "    {k:<24} {v}");
    };
    let _ = writeln!(out, "Perfil de {who}");
    let span = match (m.first_ts, m.last_ts) {
        (Some(a), Some(b)) => format!("{} → {}", fmt_utc(a), fmt_utc(b)),
        _ => "—".into(),
    };
    let _ = writeln!(
        out,
        "  {} sesiones, {} eventos, {span}",
        m.sessions, m.events
    );
    let _ = writeln!(
        out,
        "  desde {} · agentes {} · perfiles {} · privacidad {}",
        p.instances.join(", "),
        p.hosts.join(", "),
        p.profiles.join(", "),
        p.privacy.join(", ")
    );

    let _ = writeln!(out, "  Resumen");
    row(
        out,
        "tiempo de sesión",
        format!(
            "{} ({} sesiones cerradas)",
            fmt_duration(p.session_ms),
            p.sessions_closed
        ),
    );
    row(out, "tiempo del agente", fmt_duration(m.time.agent_ms));
    row(
        out,
        "esperándote",
        format!(
            "{} ({} respuestas)",
            fmt_duration(m.time.waiting_ms),
            m.time.waiting_count
        ),
    );
    row(
        out,
        "autonomía",
        m.turns.autonomy.map_or("—".into(), |a| {
            format!(
                "{a:.1} pasos por prompt ({} prompts)",
                m.turns.composer_prompts
            )
        }),
    );
    row(out, "interrupciones", m.turns.aborted.to_string());
    row(out, "bucles", m.loops.len().to_string());
    row(out, "tokens", m.tokens_total.to_string());
    row(
        out,
        "eficiencia de caché",
        m.cache_efficiency.map_or("—".into(), pct),
    );
    row(
        out,
        "costo",
        m.cost_usd.map_or("—".into(), |c| format!("{c:.4} USD")),
    );

    let _ = writeln!(out, "  Tareas (agente · sesiones · tokens · de → a)");
    for t in &p.tasks {
        let span = match (t.first_ts, t.last_ts) {
            (Some(a), Some(b)) => format!("{} → {}", date(a), date(b)),
            _ => "—".into(),
        };
        let _ = writeln!(
            out,
            "    {:<24} {} · {} · {} · {span}{}",
            t.task.as_deref().unwrap_or("(sin tarea)"),
            fmt_duration(t.agent_ms),
            t.sessions,
            t.tokens_total,
            if t.loops > 0 {
                format!(" · {} bucles", t.loops)
            } else {
                String::new()
            }
        );
    }

    let _ = writeln!(
        out,
        "  Herramientas (usos · fallos · rechazadas · p50/p95 · bucles · negadas)"
    );
    if p.tools.is_empty() {
        let _ = writeln!(out, "    ninguna");
    }
    for t in &p.tools {
        let _ = writeln!(
            out,
            "    {:<24} {} · {} ({}) · {} · {}/{} · {} · {}",
            t.tool,
            t.uses,
            t.failures,
            pct(t.failure_rate),
            t.rejected,
            fmt_duration(t.p50_ms),
            fmt_duration(t.p95_ms),
            t.loops,
            t.denied
        );
    }

    if !p.commands.is_empty() {
        let _ = writeln!(out, "  Comandos");
        for c in &p.commands {
            let _ = writeln!(out, "    {:<24} {}", c.name, c.count);
        }
    }

    let _ = writeln!(
        out,
        "  Semanas (sesiones · sesión · agente · prompts · fallos/usos de tools · interrupciones)"
    );
    for w in &p.weeks {
        let _ = writeln!(
            out,
            "    {}               {} · {} · {} · {} · {}/{} · {}",
            date(w.week_start),
            w.sessions,
            fmt_duration(w.session_ms),
            fmt_duration(w.agent_ms),
            w.composer_prompts,
            w.tool_failures,
            w.tool_uses,
            w.aborted
        );
    }
}

/// La vista legible.
pub fn render(p: &Profiles) -> String {
    let mut out = String::new();
    if p.profiles.is_empty() {
        out.push_str("Sin eventos para ese filtro.\n");
        return out;
    }
    for (i, one) in p.profiles.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        render_one(&mut out, one);
    }
    out.push_str(
        "\nCalculado en esta máquina con los eventos del collector; no se envía a ningún sitio.\n",
    );
    out
}
