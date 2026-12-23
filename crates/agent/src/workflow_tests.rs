use super::*;
use serde_json::json;
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
};

const META: &str = "export const meta = { name: 'a', description: 'b' }\n";

fn changed(body: &str) -> Option<String> {
    let whole = rewrite(&format!("{META}{body}"))?;
    let body = whole.strip_prefix(META).expect("meta is no longer first");
    Some(body.strip_suffix(LIGHT).expect("the function is not last").trim_end().to_owned())
}

#[test]
fn only_calls_change() {
    for (body, wanted) in [
        ("return agent('x')", "return __light('x')"),
        ("await parallel(a.map(f => () => agent(`see ${agent (f)} agent(`, { label: f })))",
         "await parallel(a.map(f => () => __light(`see ${__light (f)} agent(`, { label: f })))"),
        ("// agent(1)\n/* agent(2) */ const t = \"agent(3)\", r = /['\"`]agent(4)/g; agent(t)",
         "// agent(1)\n/* agent(2) */ const t = \"agent(3)\", r = /['\"`]agent(4)/g; __light(t)"),
        ("log(x.agent, { agent: 1 }, a.agent(2), myagent(3), agents); agent('é')",
         "log(x.agent, { agent: 1 }, a.agent(2), myagent(3), agents); __light('é')"),
        ("const n = (a + b) / 2 / c; if (n) { agent('x') }", "const n = (a + b) / 2 / c; if (n) { __light('x') }"),
        ("const s = `a ${ { b: `c ${1}` }.b } '`; agent(s) // end", "const s = `a ${ { b: `c ${1}` }.b } '`; __light(s) // end"),
    ] {
        assert_eq!(changed(body).as_deref(), Some(wanted), "{body}");
    }
}

#[test]
fn anything_unusual_stays() {
    for body in [
        "return 1",
        "const run = agent; run('x')",
        "a.map(agent); agent('x')",
        "log(...agent('x'))",
        "function agent(p) { return p }\nagent('x')",
        "const o = { agent(p) { return p } }; agent('x')",
        "const o = { async agent(p) { return p } }; agent('x')",
        "const f = (agent) => agent('x')",
        "const f = ({ agent }) => agent('x')",
        "const f = agent => agent('x')",
        "eval('1'); agent('x')",
        "globalThis.agent = 1; agent('x')",
        "x ? agent : y; agent('x')",
        "if (x) /'/.test(y); agent('x')",
        "const a = {} / 2; agent('x')",
        "agent('x'",
        "agent('x)",
        "agent(`x)",
        "\\u0061gent('x'); agent('y')",
        "const __light = 1; agent('x')",
        "agent",
        // A comment that ends where only JavaScript sees it, and divisions that look like patterns.
        "// c\u{2028}const agent = f\nagent('x')",
        "// c\ragent = f\nagent('x')",
        "i++ / 2; const s = 'x / y', t = 'agent(1)', u = '= / z' / 2; agent('x')",
        "const n = o.return / 2, s = 'x / y', t = 'agent(1)', u = '= / z' / 2; agent('x')",
        "const of = 4, n = of / 2, s = 'x / y', t = 'agent(1)', u = '= / z' / 2; agent('x')",
        "const JSON = 1; agent('x')",
    ] {
        assert_eq!(changed(body), None, "{body}");
    }
    assert_eq!(rewrite("const a = 1\nexport const meta = {}\nagent('x')"), None);
    assert_eq!(rewrite("agent('x')"), None);
    let once = rewrite(&format!("{META}agent('x')")).unwrap();
    assert_eq!(rewrite(&once), None);
}

#[test]
fn other_calls_stay() {
    let script = format!("{META}agent('x')");
    for (tool, call) in [
        ("Agent", json!({"script": script})),
        ("Workflow", json!({"script": script, "resumeFromRunId": "wf_1"})),
        ("Workflow", json!({"scriptPath": "/x.js"})),
        ("Workflow", json!({"name": "saved"})),
        ("Workflow", json!({})),
    ] {
        assert_eq!(light(&json!({"tool_name": tool, "tool_input": call})), None);
    }
}

#[test]
fn a_refused_call_is_not_changed_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("chat.jsonl");
    let refused = |text: &str| {
        fs::write(&path, text).unwrap();
        was_refused(path.to_str())
    };
    assert!(refused(&format!("{{}}\n{{\"content\":\"Denied: {}\",\"is_error\":true}}\n", REFUSED[0])));
    assert!(refused(&format!("{{\"content\":\"{}\",\"is_error\":true}}", REFUSED[1])));
    // Someone who only talks about it.
    assert!(!refused(&format!("{{\"content\":\"{}\"}}", REFUSED[0])));
    assert!(!was_refused(None) && !was_refused(Some("/does/not/exist")));
}

/// Runs the added function with an `agent` that notes how it was called. Needs Node, so it is skipped without it.
#[test]
fn the_added_function_keeps_every_option() {
    let test = r#"
const assert = require('assert')
let calls
const run = async (answer, ...given) => {
  calls = []
  const agent = async (...sent) => { calls.push(sent); return answer(sent[1] || {}) }
  return new Function('agent', SOURCE + ';return __light')(agent)(...given)
}
const isLight = o => o.agentType === 'general-purpose'
const S = { type: 'object', required: ['n'], properties: { n: { type: 'number' } } }
;(async () => {
  assert.equal(await run(() => 'ok', 'do', { label: 'a', model: 'm', isolation: 'worktree' }), 'ok')
  assert.equal(calls.length, 1)
  assert.deepEqual(calls[0][1], { label: 'a', model: 'm', isolation: 'worktree', agentType: 'general-purpose' })
  assert(calls[0][0].startsWith('do\n\n('))
  assert.equal(await run(o => isLight(o) ? ' NOTHING_CHANGED_YET: browser' : 'full', 'do'), 'full')
  assert.deepEqual(calls[1], ['do', undefined])
  // Work was done, so it is not done again.
  for (const report of ['I wrote a.txt\nNEEDS_FULL_AGENT: x', 'I wrote a.txt\nNOTHING_CHANGED_YET: x']) {
    assert.equal(await run(() => report, 'do'), report)
    assert.equal(calls.length, 1)
  }
  assert.equal(await run(() => undefined, 'do', { schema: S }), undefined)
  assert.equal(await run(() => ({}), 'do', { schema: S }), undefined)
  assert.equal(await run(() => null, 'do'), null)
  assert.equal(calls.length, 1)
  assert.deepEqual(await run(() => ({ result: { n: 1 } }), 'do', { schema: S }), { n: 1 })
  assert.deepEqual(calls[0][1].schema.properties.result.anyOf[0], S)
  assert.deepEqual(await run(o => isLight(o) ? { result: { needs_full: 'x' } } : { n: 2 }, 'do', { schema: S }), { n: 2 })
  assert.equal(calls[1][1].schema, S)
  for (const given of [['a', { agentType: 'Explore' }], ['a', { agentType: undefined }], ['use mcp__x__y'], ['look in the browser pane'], [5],
    ['a', { schema: { type: 'object', $defs: {} } }], ['a', { schema: { type: 'array' } }], ['a', { schema: null }],
    ['a', { schema: { type: 'object', title: 'x'.repeat(4000) } }]]) {
    await run(() => 'k', ...given)
    assert.deepEqual(calls, [[given[0], given[1]]])
  }
  await run(() => 'k', 'use mcp__memorie__memory_map')
  assert(isLight(calls[0][1]))
  await assert.rejects(run(() => { throw new Error('limit') }, 'do'), /limit/)
})().catch(error => { console.error(error); process.exit(1) })
"#;
    let source = format!("const SOURCE = {}\n{test}", json!(LIGHT));
    let Ok(run) = Command::new("node").args(["-e", &source]).stdin(Stdio::null()).output() else { return };
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

/// Real scripts of this computer, never part of the repository: MEMORIE_SCRIPTS is a folder with them.
#[test]
#[ignore = "needs a folder with scripts"]
fn real_scripts_are_still_valid() {
    let folder = PathBuf::from(env::var_os("MEMORIE_SCRIPTS").expect("MEMORIE_SCRIPTS is not set"));
    let (mut all, mut changed) = (0, 0);
    for path in fs::read_dir(&folder).unwrap().filter_map(|entry| Some(entry.ok()?.path())) {
        if path.extension().is_none_or(|end| end != "js") {
            continue;
        }
        all += 1;
        let Some(new) = rewrite(&fs::read_to_string(&path).unwrap()) else {
            println!("left alone: {}", path.display());
            continue;
        };
        changed += 1;
        fs::write(path.with_extension("out"), &new).unwrap();
        let copy = path.with_extension("check.cjs");
        fs::write(&copy, format!("(async () => {{{}\n}})", new.replacen("export const meta", "const meta", 1))).unwrap();
        let run = Command::new("node").arg("--check").arg(&copy).output().unwrap();
        assert!(run.status.success(), "{}: {}", path.display(), String::from_utf8_lossy(&run.stderr));
    }
    println!("{changed} of {all} changed");
    assert!(all > 0);
}
