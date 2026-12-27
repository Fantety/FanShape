//! Exercise the distributed binary, including its real child, pipe and OCCT DLLs.
use fanshape_kernel::{
    Format, Kernel,
    geometry::{Frame, along, cross, dot, norm, sub},
};
use fanshape_occt::OcctKernel;
use serde_json::{Value as Json, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};
const EXE: &str = env!("CARGO_BIN_EXE_fanshape");
#[path = "workflow/assets.rs"]
mod assets;
#[path = "workflow/export.rs"]
mod export;
#[path = "workflow/patch.rs"]
mod patch;
#[path = "workflow/paths.rs"]
mod paths;
#[path = "workflow/presentation.rs"]
mod presentation;
#[path = "workflow/profile.rs"]
mod profile;
#[path = "workflow/reference.rs"]
mod reference;
const SOURCE: &str = "# 参数保留\r\nparam t = 2*3 # mm\r\nlet h=t+1\r\npart a=box(32,20,h) | hole(d=5)\r\npart b=cyl(4,5,at=(50,0,0))\r\n";
// File indexers can briefly open a freshly written STEP without delete sharing.
// Only retry Windows sharing violations; a retained CAD handle must still fail.
fn remove_fixture(path: std::path::PathBuf) {
    let mut waits = [10, 25, 50, 100, 200].into_iter();
    loop {
        match fs::remove_file(&path) {
            Ok(()) => break,
            Err(e) if cfg!(windows) && e.raw_os_error() == Some(32) && waits.len() != 0 => {
                std::thread::sleep(std::time::Duration::from_millis(waits.next().unwrap()));
            }
            Err(e) => panic!("cannot remove {}: {e}", path.display()),
        }
    }
    assert!(!path.try_exists().unwrap());
}
struct Mcp {
    child: Child,
    reader: BufReader<ChildStdout>,
    id: u32,
}
impl Mcp {
    fn new(cwd: &Path) -> Self {
        Self::with_timeout(cwd, 60_000)
    }
    fn with_timeout(cwd: &Path, milliseconds: u64) -> Self {
        let mut child = Command::new(EXE)
            .env("FANSHAPE_TIMEOUT_MS", milliseconds.to_string())
            .arg("mcp")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        let mut server = Self {
            child,
            reader,
            id: 0,
        };
        let init=server.rpc("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}));
        assert_eq!(init["serverInfo"]["name"], "fanshape");
        writeln!(
            server.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        server
    }
    fn rpc(&mut self, method: &str, params: Json) -> Json {
        self.id += 1;
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        let r: Json = serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("stdout is not JSON: {e} {line}"));
        assert_eq!(r["id"], self.id, "{r}");
        assert!(r.get("error").is_none(), "{r}");
        r["result"].clone()
    }
    fn call(&mut self, name: &str, args: Json) -> Json {
        let r = self.rpc("tools/call", json!({"name":name,"arguments":args}));
        let data = &r["structuredContent"];
        assert_eq!(r["isError"], data.get("error").is_some());
        data.clone()
    }
}
impl Drop for Mcp {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}
const SKILL: &str = include_str!("../../../skills/fanshape/SKILL.md");
const MODELING: &str = include_str!("../../../skills/fanshape/references/core/modeling.md");

#[test]
fn discover_cli_guides_before_loading_a_design() {
    let dir = tempfile::tempdir().unwrap();
    let cli = |args: &[&str]| {
        let out = Command::new(EXE)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
    };
    let help = cli(&["--help"]);
    for command in ["doctor", "spec", "eval", "inspect", "lint", "export", "mcp"] {
        let detail = cli(&[command, "--help"]);
        let summary = detail.lines().next().unwrap();
        assert!(!summary.is_empty() && help.contains(summary), "{detail}");
    }
    let index = cli(&["spec"]);
    let topics: Vec<_> = SKILL
        .lines()
        .filter_map(|l| {
            l.strip_prefix("| `")?
                .split_once("` |")
                .map(|(name, _)| name)
        })
        .collect();
    let keys: Vec<_> = index
        .lines()
        .filter_map(|l| l.split_once(": ").map(|(k, _)| k))
        .filter(|k| k.bytes().all(|b| b.is_ascii_lowercase()))
        .collect();
    assert_eq!(topics, keys);
    assert!(topics.contains(&"core"));
    assert!(topics.contains(&"design"));
    assert!(topics.contains(&"reconstruction"));
    assert!(topics.contains(&"reference"));
    assert!(topics.contains(&"paths"));
    for topic in topics {
        let guide = cli(&["spec", "--topic", topic]);
        assert_eq!(guide.trim_end(), fanshape_lang::cli_spec(topic).unwrap());
        for protocol in [
            "MCP",
            "structuredContent",
            "base_revision",
            "tx checkpoint",
            "tools/call",
            r#""query":{"#,
        ] {
            assert!(!guide.contains(protocol), "{topic}: {protocol}");
        }
        if topic == "core" {
            assert_eq!(index, guide);
        }
        if topic == "parameters" {
            for flag in ["--patch", "--set", "--save", "--query"] {
                assert!(guide.contains(flag));
            }
        }
    }
}

#[test]
fn discover_protocol_guides_before_loading_a_design() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let index = m.call("inspect", json!({"topic":"core"}));
    let topics: Vec<_> = index["spec"]
        .as_str()
        .unwrap()
        .lines()
        .filter_map(|l| l.split_once(": ").map(|(k, _)| k))
        .filter(|k| k.bytes().all(|b| b.is_ascii_lowercase()))
        .collect();
    assert!(topics.contains(&"core") && topics.contains(&"parameters"));
    assert!(topics.contains(&"reconstruction"));
    for topic in topics {
        let r = m.rpc(
            "tools/call",
            json!({"name":"inspect","arguments":{"topic":topic}}),
        );
        assert_eq!(r["structuredContent"]["revision"], 0);
        let guide = fanshape_lang::spec(topic).unwrap();
        assert_eq!(r["structuredContent"]["spec"], guide);
        assert_eq!(r["content"][0]["text"], guide);
        for dependency in ["SKILL.md", "--query", "--patch", "--save", "CLI:"] {
            assert!(!guide.contains(dependency), "{topic}: {dependency}");
        }
        if topic == "parameters" {
            assert!(guide.contains("base_revision") && guide.contains("tx checkpoint"));
        }
    }
    for (name, args, hint) in [
        ("inspect", json!({"topic":"unknown"}), "topic=core"),
        ("inspect", json!({}), "eval"),
        ("inspect", json!({"file":"draft.iforge"}), "query.file"),
        (
            "inspect",
            json!({"query":{"kind":"section","offest":2}}),
            "topic=inspection",
        ),
        ("tx", json!({"action":"checkpoint"}), "tag"),
    ] {
        let r = m.call(name, args);
        assert_eq!(r["state_changed"], false);
        assert_eq!(r["revision"], 0);
        assert!(
            r["error"]["suggestion"].as_str().unwrap().contains(hint),
            "{r}"
        );
    }
}

fn skill_cli(cwd: &Path, args: &[&str]) -> Json {
    assert!(matches!(
        args.first(),
        Some(&"eval" | &"inspect" | &"lint" | &"export")
    ));
    let out = Command::new(EXE)
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn skill_examples_build_edit_check_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let block = |lang: &str| {
        SKILL
            .split_once(&format!("```{lang}"))
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0
            .trim()
    };
    fs::write(dir.path().join("plate.iforge"), block("text")).unwrap();
    // These documented commands use plain words and single-quoted arguments.
    // Do not run the Markdown through a shell.
    let reports: Vec<_> = block("sh")
        .lines()
        .map(|line| {
            let mut args = Vec::new();
            for (i, value) in line
                .strip_prefix("fanshape ")
                .unwrap()
                .split('\'')
                .enumerate()
            {
                if i % 2 == 0 {
                    args.extend(value.split_whitespace());
                } else {
                    args.push(value);
                }
            }
            skill_cli(dir.path(), &args)
        })
        .collect();
    assert_eq!(reports.len(), 7);
    assert_eq!(reports[0]["parts"]["plate"]["size"], json!([80., 50., 8.]));
    assert_eq!(reports[1]["params"]["width"], 100.);
    let volume = |n: usize| reports[n]["parts"]["plate"]["volume"].as_f64().unwrap();
    assert!((volume(1) - volume(2) - 128. * std::f64::consts::PI).abs() < 1e-5);
    assert!(reports[3]["source"].as_str().unwrap().contains("hole(d=8)"));
    assert_eq!(reports[4]["lint"], true);
    assert_eq!(reports[6]["verified"], true);
    assert_eq!(reports[6]["checks"]["source_match"], true);
}

#[test]
fn skill_spatial_queries_run_as_written_on_the_linked_examples() {
    let dir = tempfile::tempdir().unwrap();
    let inspect = |file: &str, kind: &str| {
        let query = MODELING
            .split('`')
            .find(|s| serde_json::from_str::<Json>(s).is_ok_and(|q| q["kind"] == kind))
            .unwrap_or_else(|| panic!("missing {kind} query in Skill"));
        skill_cli(dir.path(), &["inspect", file, "--query", query, "--json"])
    };
    let pin = include_str!("../../../skills/fanshape/assets/examples/relative_datums.iforge");
    fs::write(dir.path().join("pin.iforge"), pin).unwrap();
    let datums = inspect("pin.iforge", "datums");
    assert_eq!(
        datums["entries"]["pin_tip"]["world_frame"]["origin"],
        json!([30., 32., 10.])
    );
    let points = inspect("pin.iforge", "sketch");
    assert_eq!(
        points["points"]["center"]["solved_world"],
        json!([30., 24., 10.])
    );
    let graph = inspect("pin.iforge", "dependencies");
    let edges = graph["edges"].as_array().unwrap();
    for (role, name) in [
        ("depends_on", "pin_length"),
        ("owned_by", "pin"),
        ("consumed_by", "placement"),
    ] {
        assert!(
            edges
                .iter()
                .any(|e| e["from"] == "pin_tip" && e["kind"] == role && e["to"] == name)
        );
    }
    let housing = include_str!("../../../skills/fanshape/assets/examples/bound_interfaces.iforge");
    fs::write(dir.path().join("housing.iforge"), housing).unwrap();
    let candidates = inspect("housing.iforge", "interfaces");
    assert_eq!(candidates["total"], 1);
    let rule = candidates["entries"][0]["forge_script"].as_str().unwrap();
    let replay = skill_cli(
        dir.path(),
        &[
            "eval",
            "--code",
            &format!("{housing}\nlet checked = {rule}"),
            "--json",
        ],
    );
    assert_eq!(replay["valid"], true, "{replay}");
}

#[test]
fn named_acceptance_is_read_only_and_distinguishes_contact_from_zero_clearance() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src = "part a=box(2,2,2);part b=box(2,2,2,at=(2,0,0));part c=box(2,2,2,at=(5,0,0));part d=box(1,1,1)";
    let q = json!({"kind":"acceptance","checks":[
        {"id":"seat","type":"contact","a":"a","b":"b"},
        {"id":"gap","type":"clearance","a":"a","b":"c","minimum":0},
        {"id":"lift","type":"contact","a":"a","b":"c"},
        {"id":"unknown","type":"contact","a":"missing","b":"c"},
        {"id":"overlap","type":"contact","a":"a","b":"d"}
    ]});
    let built = m.call("eval", json!({"code":src,"out":["body.iforge"]}));
    let r = m.rpc(
        "tools/call",
        json!({"name":"inspect","arguments":{"query":q}}),
    );
    assert_eq!(r["isError"], false, "{r}");
    assert!(
        r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("2 violations, 1 unresolved")
    );
    let report = &r["structuredContent"];
    assert_eq!(report["revision"], built["revision"]);
    assert_eq!(report["passed"], 2);
    assert_eq!(report["distinct_pairs"], 4);
    assert_eq!(report["results"][3]["evidence"]["state"], "unchecked");
    assert_eq!(report["results"][4]["evidence"]["state"], "penetrating");
    let cli = skill_cli(
        dir.path(),
        &[
            "inspect",
            "body.iforge",
            "--query",
            &q.to_string(),
            "--json",
        ],
    );
    assert_eq!(cli["results"], report["results"]);
    for args in [
        json!({"query":q,"part":"a"}),
        json!({"query":q,"file":"body.step"}),
        json!({"query":{"kind":"acceptance","checks":[{"id":"x","type":"contact","a":"a","b":"b","minimum":0}]}}),
        json!({"query":{"kind":"acceptance","checks":[{"id":"x","type":"clearance","a":"a","b":"b"}]}}),
    ] {
        let r = m.call("inspect", args);
        assert_eq!(r["error"]["code"], "E_TYPE", "{r}");
        assert_eq!(r["revision"], built["revision"]);
    }
}

#[test]
fn trial_is_a_read_only_design_query_in_both_adapters() {
    let src =
        "param span=6;param edge=4;part fixed=box(edge,4,4);part cap=box(4,4,4,at=(span,0,0))";
    let q = json!({"kind":"trial","candidates":[
        {"id":"seated","set":{"span":4}},
        {"id":"bad","set":{"edge":-1}},
        {"id":"limit","set":{"span":5}},
        {"id":"safe","set":{"edge":3}}
    ],"checks":[{"id":"space","type":"clearance","a":"fixed","b":"cap","minimum":1}]});
    let verify = |data: &Json| {
        assert_eq!(data["mode"], "trial", "{data}");
        assert_eq!(
            data["counts"],
            json!({"pass":1,"violation":1,"unresolved":1,"build_failed":1})
        );
        assert_eq!(data["candidates"][3]["results"][0]["measured"], 2.5);
        assert_eq!(data["base_revision"], data["revision"]);
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("model.iforge");
    fs::write(&file, src).unwrap();
    let query = q.to_string();
    verify(&skill_cli(
        dir.path(),
        &["inspect", "model.iforge", "--query", &query, "--json"],
    ));
    let output = Command::new(EXE)
        .current_dir(dir.path())
        .args(["inspect", "model.iforge", "--query", &query])
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success()
            && text.contains("Read-only trial")
            && text.contains("build_failed")
            && text.contains("--json"),
        "{text}"
    );
    assert_eq!(fs::read_to_string(file).unwrap(), src);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    let session = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(session.path());
    let base = m.call("eval", json!({"code":src}));
    let reply = m.rpc(
        "tools/call",
        json!({"name":"inspect","arguments":{"query":q}}),
    );
    assert_eq!(reply["isError"], false, "{reply}");
    verify(&reply["structuredContent"]);
    let text = reply["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("base_revision=1")
            && text.contains("nothing committed")
            && !text.contains("--json")
    );
    let after = m.call("inspect", json!({}));
    assert_eq!(after["revision"], base["revision"]);
    assert_eq!(after["parts"], base["parts"]);
}

#[test]
fn advertised_queries_work_and_report_their_scope() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let tools = m.rpc("tools/list", json!({}));
    let query = &tools["tools"][1]["inputSchema"]["properties"]["query"];
    let kinds = &query["properties"]["kind"]["enum"];
    assert_eq!(query["required"], json!(["kind"]));
    assert_eq!(
        kinds,
        &json!(
            fanshape_core::Query::CATALOG
                .iter()
                .map(|s| s.kind)
                .collect::<Vec<_>>()
        )
    );
    let docs = ["inspection", "structure", "sketches", "assembly", "motion"]
        .map(|topic| fanshape_lang::spec(topic).unwrap())
        .join("\n");
    let src = include_str!("../../../examples/indexing-lever.iforge");
    let build = m.call("eval", json!({"code":src}));
    assert_eq!(build["valid"], true);
    for (args, expected) in [
        (json!({"part":"stop","query":{"kind":"faces"}}), "faces"),
        (json!({"part":"stop","query":{"kind":"edges"}}), "edges"),
        (
            json!({"part":"stop","query":{"kind":"section","offset":2}}),
            "mm",
        ),
        (
            json!({"part":"stop","query":{"kind":"adjacency"}}),
            "adjacency",
        ),
        (
            json!({"part":"stop","query":{"kind":"features"}}),
            "features",
        ),
        (
            json!({"part":"base","query":{"kind":"structure"}}),
            "kind=relations",
        ),
        (
            json!({"part":"base","query":{"kind":"relations"}}),
            "relations",
        ),
        (
            json!({"part":"stop","query":{"kind":"thickness","samples":2}}),
            "not global",
        ),
        (
            json!({"query":{"kind":"distance","a":"arm","b":"stop"}}),
            "mm",
        ),
        (
            json!({"query":{"kind":"interference","a":"arm","b":"stop"}}),
            "mm³",
        ),
        (json!({"query":{"kind":"assembly"}}), "kind=motion"),
        (
            json!({"query":{"kind":"motion","drives":[{"joint":"hinge","coordinate":"angle","from":0,"to":20}],"steps":2,"duration":1}}),
            "unchecked",
        ),
        (
            json!({"query":{"kind":"sketch","name":"s","code":"let s=sketch([pt(o,0,0)],[scircle(c,o,4)])"}}),
            "movable",
        ),
    ] {
        let kind = args["query"]["kind"].as_str().unwrap();
        assert!(kinds.as_array().unwrap().contains(&json!(kind)), "{kind}");
        assert!(
            docs.contains(&format!("kind:{kind}")) || docs.contains(&format!(r#""kind":"{kind}""#)),
            "{kind}"
        );
        let r = m.rpc("tools/call", json!({"name":"inspect","arguments":args}));
        let data = &r["structuredContent"];
        assert_eq!(r["isError"], false, "{kind}: {data}");
        assert_eq!(data["revision"], build["revision"]);
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(
            !text.is_empty() && text.contains(expected),
            "{kind}: {text}"
        );
    }
    let rejected = m.call(
        "inspect",
        json!({"query":{"kind":"motion","drives":[],"steps":2,"duration":1}}),
    );
    assert_eq!(rejected["error"]["code"], "E_BUDGET");
    assert!(
        rejected["error"]["suggestion"]
            .as_str()
            .unwrap()
            .contains("topic=motion")
    );
    assert_eq!(m.call("inspect", json!({}))["parts"], build["parts"]);
}

#[test]
fn end_to_end_session() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    let list = m.rpc("tools/list", json!({}));
    // Budget includes the query enum, argument example and delivery guards.
    let bytes = list["tools"].to_string().len();
    assert!(bytes <= 3072, "{bytes} bytes of tool schema");
    assert_eq!(
        list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["eval", "inspect", "tx", "export"]
    );
    let r=m.rpc("tools/call",json!({"name":"eval","arguments":{"code":SOURCE,"size":256,"part":"a","out":["图纸.iforge","a.step","a.brep","a.stl","a.png"]}}));
    assert_eq!(r["isError"], false, "{}", r["structuredContent"]);
    assert!(
        r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("full build")
    );
    let first = &r["structuredContent"];
    assert_eq!(first["revision"], 1);
    assert_eq!(first["exports"].as_array().unwrap().len(), 5);
    assert!(
        r["content"][1]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBOR")
    );
    let png = fs::read(root.join("a.png")).unwrap();
    assert_eq!(&png[16..24], &[0, 0, 1, 0, 0, 0, 1, 0]);
    let stl = fs::read(root.join("a.stl")).unwrap();
    assert_eq!(
        stl.len(),
        84 + 50 * u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize
    );
    let k = OcctKernel::new().unwrap();
    for (path, format) in [("a.step", Format::Step), ("a.brep", Format::Brep)] {
        let s = k.read(&root.join(path), format).unwrap();
        let info = k.analyze(&s, true).unwrap();
        assert_eq!(info.solids, 1);
        assert!((info.volume - (32. * 20. - 6.25 * std::f64::consts::PI) * 7.).abs() < 1e-6);
    }
    for lint in [false, true] {
        let r = m.rpc(
            "tools/call",
            json!({"name":"inspect","arguments":{"lint":lint}}),
        );
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("mm³") && text.contains("mm²") && !text.contains("measurement"),
            "{text}"
        );
        assert_eq!(text.contains("deep check passed"), lint);
        assert_eq!(r["structuredContent"]["parts"], first["parts"]);
        assert!(r["structuredContent"]["validation"]["a"]["measurement"].is_object());
    }
    assert_eq!(
        m.call(
            "inspect",
            json!({"query":{"kind":"distance","a":"a","b":"b"}})
        )["distance"],
        30.
    );
    assert_eq!(
        m.call("tx", json!({"action":"checkpoint","tag":"good"}))["checkpoint"],
        "good"
    );
    let edit = m.rpc(
        "tools/call",
        json!({"name":"eval","arguments":{"set":{"t":10}}}),
    );
    let text = edit["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("delta") && text.contains("stale") && text.contains("inspect"));
    let d = &edit["structuredContent"];
    assert_eq!(d["revision"], 2);
    assert_eq!(d["changed"]["t"], json!([6., 10.]));
    assert_eq!(d["stale"].as_array().unwrap().len(), 5);
    assert!(d["parts"].get("b").is_none());
    assert_eq!(d["parts"]["a"]["size"][2], 11.);
    for args in [
        json!({"set":{"t":-1}}),
        json!({"code":"part t=box(2,3,4) | fillet(vertical,10)"}),
        json!({"code":"let a=b;let b=a"}),
        json!({"paths":["ignored.png"]}),
        json!({"code":SOURCE,"file":"x.iforge"}),
    ] {
        let bad = m.call("eval", args);
        assert_eq!(bad["state_changed"], false, "{bad}");
        assert_eq!(bad["revision"], 2);
    }
    assert_eq!(m.call("inspect", json!({}))["params"]["t"], 10.);
    let r = m.call(
        "export",
        json!({"paths":["图纸.iforge","bad.xyz","nonexistent/x.step"]}),
    );
    assert_eq!(r["error"]["code"], "E_EXPORT");
    assert_eq!(r["exports"], json!(["图纸.iforge"]));
    assert_eq!(r["failures"].as_array().unwrap().len(), 2);
    assert_eq!(
        fs::read_to_string(root.join("图纸.iforge")).unwrap(),
        SOURCE.replace("2*3", "10")
    );
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"good"}))["revision"],
        3
    );
    assert_eq!(m.call("inspect", json!({}))["parts"], first["parts"]);
    assert_eq!(m.call("tx", json!({"action":"undo"}))["revision"], 4);
    assert_eq!(m.call("inspect", json!({}))["params"]["t"], 10.);
    let partial = m.rpc("tools/call", json!({"name":"eval","arguments":{"file":"图纸.iforge","set":{"t":12},"out":["图纸.iforge","again.step"]}}));
    let text = partial["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("committed")
            && text.contains("again.step")
            && text.contains("retry only failed"),
        "{text}"
    );
    let r = &partial["structuredContent"];
    assert_eq!(r["state_changed"], true);
    assert_eq!(r["exports"], json!(["again.step"]));
    assert_eq!(r["error"]["code"], "E_EXPORT");
    assert_eq!(
        fs::read_to_string(root.join("图纸.iforge")).unwrap(),
        SOURCE.replace("2*3", "10")
    );
    assert_eq!(m.call("inspect", json!({}))["params"]["t"], 12.);
    assert_eq!(m.call("tx", json!({"action":"reset"}))["active"], false);
    assert!(m.call("inspect", json!({})).get("error").is_some());
    assert!(fs::read_dir(root).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".ifg-")
    }));
}
#[test]
fn worker_loss_does_not_replay_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = Mcp::new(dir.path());
    let mut b = Mcp::new(dir.path());
    assert_eq!(a.call("eval", json!({"code":SOURCE}))["revision"], 1);
    assert_eq!(
        b.call("eval", json!({"code":SOURCE,"set":{"t":8}}))["revision"],
        1
    );
    stop_test_worker(&a);
    let fail = a.call("eval", json!({"set":{"t":12}}));
    assert_eq!(fail["error"]["code"], "E_KERNEL");
    assert_eq!(fail["state_changed"], false);
    assert_eq!(a.call("inspect", json!({}))["params"]["t"], 6.);
    assert_eq!(a.call("inspect", json!({}))["parts"]["a"]["size"][2], 7.);
    assert_eq!(b.call("inspect", json!({}))["params"]["t"], 8.);
    assert_eq!(a.call("eval", json!({"set":{"t":9}}))["revision"], 2);
}
#[test]
fn cli_stdin_unicode_and_exit_codes() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("设计 文件");
    fs::create_dir(&root).unwrap();
    let mut p = Command::new(EXE)
        .current_dir(&root)
        .args([
            "eval",
            "-",
            "--json",
            "--out",
            "零件.step",
            "--out",
            "零件.brep",
            "--save",
            "源.iforge",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(SOURCE.as_bytes())
        .unwrap();
    let out = p.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    for (args, code) in [
        (vec!["eval", "--code", "part a=("], 2),
        (
            vec!["eval", "--code", "part a=box(4,4,4)|fillet(vertical,20)"],
            3,
        ),
        (vec!["eval", "源.iforge", "--out", "a.xyz"], 5),
        (vec!["lint", "源.iforge"], 0),
    ] {
        let r = Command::new(EXE)
            .current_dir(&root)
            .args(&args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(
            r.status.code(),
            Some(code),
            "{args:?}: {}",
            String::from_utf8_lossy(&r.stdout)
        );
        assert!(serde_json::from_slice::<Json>(&r.stdout).is_ok());
    }
    let r = Command::new(EXE)
        .env("FANSHAPE_TIMEOUT_MS", "0")
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(4));
}
#[test]
fn portable_probe_checks_exchange() {
    let out = Command::new(EXE)
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    let r: Json = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.status.success(), "{r}");
    assert_eq!(r["roundtrip"], json!(["step", "brep"]));
}
#[test]
fn argument_errors_are_machine_readable() {
    for args in [
        vec!["eval", "--set", "bad"],
        vec!["eval", "file.iforge", "--code", "part test=box(1,1,1)"],
        vec!["inspect", "file.iforge", "--query", "{bad"],
    ] {
        let r = Command::new(EXE)
            .args(&args)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(r.status.code(), Some(2));
        let v: Json = serde_json::from_slice(&r.stdout).unwrap();
        assert_eq!(v["error"]["code"], "E_TYPE");
        assert_eq!(v["state_changed"], false);
    }
}

#[test]
fn deadline_replays_last_commit_and_accepts_next_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::with_timeout(dir.path(), 1500);
    let first = m.call("eval", json!({"code":SOURCE}));
    assert_eq!(first["revision"], 1, "{first}");
    // This design takes substantially longer than a second to rebuild. The
    // previous design remains cheap to replay under the same deadline.
    let result = m.call(
        "eval",
        json!({"code":"part heavy=box(500,500,5) | hole(d=2,at=grid(32,32,450,450))"}),
    );
    assert_eq!(result["error"]["code"], "E_KERNEL", "{result}");
    assert!(
        result["error"]["reason"]
            .as_str()
            .unwrap()
            .contains("timeout")
    );
    assert_eq!(result["state_changed"], false);
    let recovered = m.call("inspect", json!({"lint":true}));
    assert_eq!(recovered["revision"], 1);
    assert_eq!(recovered["parts"], first["parts"]);
    let edited = m.call("eval", json!({"set":{"t":11}}));
    assert_eq!(edited["revision"], 2);
    assert_eq!(edited["parts"]["a"]["size"][2], 12.);
}

#[test]
fn geometry_reports_and_failed_candidates_are_revision_local() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(tmp.path());
    let first = m.call(
        "eval",
        json!({"code":"param x0=0;part p=box(20,20,5)|hole(d=4,at=(x0,0),tag=drill)"}),
    );
    assert_eq!(first["validation"]["p"]["self_intersection_checked"], true);
    assert!(first["validation"]["p"]["measurement"]["volume_error"].is_number());
    for args in [
        json!({"set":{"x0":8.00001},"out":["candidate.step"]}),
        json!({"code":"part p=box(20,20,5,at=linear(2,(0,0)))"}),
        json!({"code":"part p=box(20,20,5)|hole(d=4,cbore=8,cbdepth=5.005)"}),
        json!({"code":"part p=box(50,50,5)|cut(cyl(1,7,at=linear(33,(3,0))),at=grid(6,6,12,12))"}),
    ] {
        let bad = m.call("eval", args);
        assert_eq!(bad["revision"], 1, "{bad}");
        assert_eq!(bad["state_changed"], false);
        assert_eq!(
            m.call("inspect", json!({"lint":true}))["parts"],
            first["parts"]
        );
    }
    assert!(!tmp.path().join("candidate.step").exists());
    let edit = m.call("eval", json!({"set":{"x0":1}}));
    assert_eq!(edit["revision"], 2);
    assert_eq!(edit["reused_features"]["p"], 1);
    let edges = m.call("inspect", json!({"part":"p","query":{"kind":"edges"}}));
    assert_eq!(edges["tags"]["drill"], 1);
    assert!(edges["history"]["origins"].is_object());
}

#[cfg(unix)]
fn stop_test_worker(server: &Mcp) {
    // Identify only the direct worker of this still-running test server.
    let ps = Command::new("ps")
        .args(["-axww", "-o", "pid=,ppid=,command="])
        .output()
        .unwrap();
    assert!(ps.status.success());
    let parent = server.child.id().to_string();
    let matches: Vec<i32> = String::from_utf8_lossy(&ps.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            (fields.next()? == parent && fields.next_back()? == "__worker").then_some(pid)
        })
        .collect();
    assert_eq!(matches.len(), 1);
    assert!(matches[0] > 1);
    // SAFETY: positive PID of our own child, verified above.
    assert_eq!(unsafe { libc::kill(matches[0], libc::SIGKILL) }, 0);
}

#[cfg(windows)]
fn stop_test_worker(server: &Mcp) {
    // Target only this test's child worker, not other FanShape processes.
    let kill = format!(
        r#"$w=@(Get-CimInstance Win32_Process -Filter "ParentProcessId = {} AND Name = 'fanshape.exe'"); if($w.Count -ne 1 -or $w[0].CommandLine -notmatch '__worker'){{exit 1}}; Stop-Process -Id $w[0].ProcessId -Force -ErrorAction Stop"#,
        server.child.id()
    );
    let run = |shell: &str| {
        Command::new(shell)
            .args(["-NoProfile", "-Command", &kill])
            .status()
    };
    let status = match run("pwsh") {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => run("powershell.exe"),
        result => result,
    };
    assert!(status.unwrap().success());
}
#[test]
fn arc_travel_and_rigid_bore_rebuild_and_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src = include_str!("../../../examples/sketch-sector.iforge");
    let spec = m.call("inspect", json!({"topic":"sketches"}));
    for signature in ["arc_length(id,value)", "rigid(members)"] {
        assert!(spec["spec"].as_str().unwrap().contains(signature));
    }
    let initial = m.call("eval", json!({"code":src}));
    assert_eq!(initial["revision"], 1, "{initial}");
    let q = json!({"query":{"kind":"sketch","name":"outline"}});
    let result = m.rpc("tools/call", json!({"name":"inspect","arguments":q}));
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("rigid=1") && text.contains("length=48 mm") && text.len() < 220,
        "{text}"
    );
    let first = &result["structuredContent"];
    assert!(first["equations"].as_array().unwrap().len() > 5);
    let changed=m.call("eval",json!({"set":{"travel":104,"bearing":-35,"r":26,"bore_r":2.5},"out":["sector.iforge","sector.step"]}));
    assert_eq!(changed["revision"], 2, "{changed}");
    let expected = 5. * (26. * 104. / 2. - std::f64::consts::PI * 2.5_f64.powi(2));
    assert!((changed["parts"]["sector"]["volume"].as_f64().unwrap() / expected - 1.).abs() < 1e-6);
    let solved = m.call("inspect", q.clone());
    assert_eq!(solved["ready"], true);
    let arc = &solved["curves"]["rim"];
    assert!((arc["sweep_deg"].as_f64().unwrap() - 4_f64.to_degrees()).abs() < 1e-7);
    let step = m.call(
        "inspect",
        json!({"file":"sector.step","query":{"kind":"features","type":"hole","unique":true}}),
    );
    let hole = &step["features"][0];
    assert!((hole["diameter"].as_f64().unwrap() - 5.).abs() < 1e-6);
    let (s, c) = (-35_f64).to_radians().sin_cos();
    for (i, v) in [13. * c - 5.2 * s, 13. * s + 5.2 * c]
        .into_iter()
        .enumerate()
    {
        assert!((hole["start"][i].as_f64().unwrap() - v).abs() < 1e-6);
    }
    let bad = m.call("eval", json!({"set":{"travel":170}}));
    assert_eq!(bad["error"]["code"], "E_SKETCH_CONFLICT", "{bad}");
    assert_eq!(bad["state_changed"], false);
    assert_eq!(m.call("inspect", q.clone()), solved);
    m.call("tx", json!({"action":"undo"}));
    assert_eq!(m.call("inspect", q.clone())["points"], first["points"]);
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args([
            "inspect",
            "sector.iforge",
            "--query",
            r#"{"kind":"sketch","name":"outline"}"#,
            "--json",
        ])
        .output()
        .unwrap();
    assert!(cli.status.success());
    let reopened: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(reopened["curves"], solved["curves"]);
}

#[test]
fn sketch_inspection_and_recovery_are_revision_local() {
    let dir = tempfile::tempdir().unwrap();
    let sketch = include_str!("../../../examples/sketch-bracket.iforge");
    let mut m = Mcp::new(dir.path());
    let draft = sketch
        .split("part bracket")
        .next()
        .unwrap()
        .replace("dy(a,f,height),", "");
    let path = dir.path().join("draft.iforge");
    fs::write(&path, &draft).unwrap();
    let cli = Command::new(EXE)
        .arg("inspect")
        .arg(&path)
        .args(["--query", r#"{"kind":"sketch","name":"outline"}"#, "--json"])
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stdout)
    );
    let d: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(d["dof"], 1);
    assert_eq!(d["revision"], 0);
    assert_eq!(
        m.call(
            "inspect",
            json!({"query":{"kind":"sketch","name":"outline","code":draft}})
        ),
        d
    );
    assert_eq!(
        m.call(
            "inspect",
            json!({"query":{"kind":"sketch","name":"outline","file":path}})
        ),
        d
    );
    assert!(m.call("inspect", json!({}))["error"].is_object());
    let initial = m.call("eval", json!({"code":sketch}));
    assert_eq!(initial["revision"], 1, "{initial}");
    let query = json!({"query":{"kind":"sketch","name":"outline"}});
    let solved = m.call("inspect", query.clone());
    assert_eq!(solved["dof"], 0);
    m.call("tx", json!({"action":"checkpoint","tag":"start"}));
    let changed = m.call("eval", json!({"set":{"height":55}}));
    assert_eq!(changed["revision"], 2, "{changed}");
    let bad = m.call(
        "eval",
        json!({"code":sketch.replace("reference(a,d)","dy(a,f,100)")}),
    );
    assert_eq!(bad["error"]["code"], "E_SKETCH_CONFLICT");
    assert_eq!(bad["state_changed"], false);
    assert_eq!(
        m.call(
            "inspect",
            json!({"query":{"kind":"sketch","name":"outline","code":draft}})
        )["revision"],
        2
    );
    stop_test_worker(&m);
    assert_eq!(
        m.call("inspect", query.clone())["error"]["code"],
        "E_KERNEL"
    );
    let replay = m.call("inspect", query.clone());
    assert_eq!(replay["revision"], 2);
    assert!((replay["points"]["f"]["xy"][1].as_f64().unwrap() - 55.).abs() < 1e-6);
    m.call("tx", json!({"action":"undo"}));
    assert_eq!(m.call("inspect", query.clone())["points"], solved["points"]);
    m.call("eval", json!({"set":{"height":62}}));
    m.call("tx", json!({"action":"rollback","tag":"start"}));
    assert_eq!(m.call("inspect", json!({}))["parts"], initial["parts"]);
}

#[test]
fn read_only_cad_snapshots_and_face_queries_survive_worker_replay() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    let built = m.call(
        "eval",
        json!({"code":SOURCE,"part":"a","out":["单件.stp","one.brep"]}),
    );
    assert_eq!(built["revision"], 1, "{built}");
    let multi = m.call("export", json!({"paths":["pair.brep"]}));
    assert!(multi.get("error").is_none(), "{multi}");
    let filter = json!({"kind":"faces","type":"cylinder","radius":2.5,"axis":"z","unique":true});
    let from_design = m.call("inspect", json!({"part":"a","query":filter}));
    assert_eq!(from_design["count"], 1, "{from_design}");
    let area = from_design["faces"][0]["area"].as_f64().unwrap();
    assert!((area - 35. * std::f64::consts::PI).abs() < 1e-6);
    let mut pinned = json!({});
    for file in ["单件.stp", "one.brep"] {
        let original = fs::read(root.join(file)).unwrap();
        let data = m.call("inspect", json!({"file":file,"query":filter}));
        assert_eq!(data["revision"], 1, "{data}");
        assert_eq!(data["asset"]["solids"], 1, "{data}");
        assert_eq!(
            data["members"][0]["validation"]["self_intersection_checked"],
            true
        );
        assert_eq!(data["asset"]["bytes"], original.len());
        assert_eq!(data["count"], 1, "{data}");
        let sha = data["asset"]["sha256"].as_str().unwrap();
        assert_eq!(sha.len(), 64);
        let cli = Command::new(EXE)
            .current_dir(root)
            .args([
                "inspect",
                file,
                "--sha256",
                sha,
                "--member",
                "1",
                "--query",
                &filter.to_string(),
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            cli.status.success(),
            "{}",
            String::from_utf8_lossy(&cli.stdout)
        );
        let result: Json = serde_json::from_slice(&cli.stdout).unwrap();
        assert_eq!(result["revision"], 0);
        assert_eq!(result["asset"], data["asset"]);
        assert_eq!(result["faces"], data["faces"]);
        assert_eq!(fs::read(root.join(file)).unwrap(), original);
        pinned = json!({"file":file,"sha256":sha,"query":filter});
    }
    let pair = m.call("inspect", json!({"file":"pair.brep"}));
    assert_eq!(pair["members"].as_array().unwrap().len(), 2, "{pair}");
    let structure = m.call("inspect",json!({"file":"pair.brep","sha256":pair["asset"]["sha256"],"member":1,"query":{"kind":"structure"}}));
    assert_eq!(structure["hole_count"], 1, "{structure}");
    let missing = m.call(
        "inspect",
        json!({"file":"pair.brep","query":{"kind":"structure"}}),
    );
    assert_eq!(missing["state_changed"], false, "{missing}");
    let changed=m.call("inspect",json!({"file":"pair.brep","member":1,"sha256":pinned["sha256"],"query":{"kind":"relations","type":"hole_system"}}));
    assert_eq!(changed["error"]["code"], "E_ASSET_CHANGED", "{changed}");
    let second = m.call(
        "inspect",
        json!({"file":"pair.brep","member":2,"query":{"kind":"section"}}),
    );
    assert_eq!(second["members"][0]["member"], 2, "{second}");
    assert!((second["length"].as_f64().unwrap() - 8. * std::f64::consts::PI).abs() < 1e-6);
    for bad in [
        json!({"file":"pair.brep","query":filter}),
        json!({"file":"pair.brep","member":0}),
        json!({"file":"missing.brep"}),
        json!({"file":"one.brep","part":"a"}),
        json!({"file":"one.brep","query":{"kind":"sketch","name":"s"}}),
        json!({"file":"one.stl"}),
        json!({"member":1}),
    ] {
        let err = m.call("inspect", bad);
        assert_eq!(err["state_changed"], false, "{err}");
    }
    let before_restart = m.call("inspect", pinned.clone());
    assert_eq!(before_restart["count"], 1);
    stop_test_worker(&m);
    assert!(m.call("inspect", pinned.clone())["error"].is_object());
    assert_eq!(
        m.call("inspect", pinned.clone())["faces"],
        before_restart["faces"]
    );
    fs::write(root.join("one.brep"), b"replaced").unwrap();
    let err = m.call("inspect", pinned);
    assert_eq!(err["error"]["code"], "E_ASSET_CHANGED", "{err}");
    assert_eq!(err["revision"], 1);
    assert_eq!(
        m.call("inspect", json!({"lint":true}))["parts"],
        built["parts"]
    );
    assert!(
        m.call("tx", json!({"action":"undo"}))
            .get("error")
            .is_none()
    );
    assert!(m.call("inspect", json!({}))["error"].is_object());
}

#[test]
fn strict_query_fields_for_active_and_external_models() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let model=m.call("eval",json!({"code":"part p=box(10,20,30); part q=box(5,5,5,at=(80,0,0))","part":"p","out":["one.brep"]}));
    assert_eq!(model["revision"], 1, "{model}");
    for target in [json!({"part":"p"}), json!({"file":"one.brep"})] {
        let mut args = target.clone();
        args["query"] = json!({"kind":"section"});
        let section = m.call("inspect", args.clone());
        assert_eq!(section["edges"], 4, "{section}");
        args["query"] = json!({"kind":"section","offset":100});
        assert_eq!(m.call("inspect", args.clone())["edges"], 0);
        for bad in [
            json!({"kind":"section","offest":100}),
            json!({"kind":"section","axis":null}),
            json!({"kind":"section","offset":null}),
            json!({"kind":"faces","raidus":1}),
            json!({"kind":"features","type":"hole","subtype":"rectangular"}),
            json!({"kind":"features","subtype":"counterbore"}),
            json!({"kind":"edges","axis":"z"}),
        ] {
            args["query"] = bad;
            let err = m.call("inspect", args.clone());
            assert_eq!(err["error"]["code"], "E_TYPE", "{args}: {err}");
            assert_eq!(err["state_changed"], false);
            assert_eq!(err["revision"], 1);
        }
    }
    for kind in ["distance", "interference"] {
        let err = m.call(
            "inspect",
            json!({"query":{"kind":kind,"a":"p","b":"q","typo":1}}),
        );
        assert_eq!(err["error"]["code"], "E_TYPE", "{err}");
        assert_eq!(err["revision"], 1);
    }
    assert_eq!(m.call("inspect", json!({}))["parts"], model["parts"]);
}

#[test]
fn read_flange_design_mating_plate_and_recover_without_the_external_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    let help = m.call("inspect", json!({"topic":"inspection"}));
    assert!(help["spec"].as_str().unwrap().contains("adjacency"));
    let src = include_str!("../../../examples/flange.iforge");
    let built = m.call(
        "eval",
        json!({"code":src,"out":["input.step","input.brep"]}),
    );
    assert_eq!(built["revision"], 1, "{built}");
    m.call("tx", json!({"action":"checkpoint","tag":"before"}));
    let query = json!({"kind":"features","detail":true});
    let local = m.call("inspect", json!({"part":"flange","query":query}));
    let mut source_pattern = Json::Null;
    for path in ["input.step", "input.brep"] {
        let result = m.rpc(
            "tools/call",
            json!({"name":"inspect","arguments":{"file":path,"query":query}}),
        );
        let data = &result["structuredContent"];
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("PCD=76") && text.contains("Ø40") && text.len() < 400,
            "{text}"
        );
        assert!(!text.contains("boundary_edges"));
        assert_eq!(data["counts"], local["counts"]);
        assert_eq!(data["counts"]["hole"], 7);
        assert_eq!(data["revision"], 1);
        let features = data["features"].as_array().unwrap();
        let pattern = features.iter().find(|f| f["type"] == "pattern").unwrap();
        assert_eq!(pattern["count"], 6);
        assert!((pattern["pcd"].as_f64().unwrap() - 76.).abs() < 0.001);
        assert_eq!(pattern["members"].as_array().unwrap().len(), 6);
        let target = features.iter().find(|f| f["type"] == "hole").unwrap();
        let args = json!({"file":path,"sha256":data["asset"]["sha256"],"query":{"kind":"adjacency","face":target["faces"][0]}});
        let graph = m.call("inspect", args.clone());
        assert_eq!(graph["count"], 1, "{graph}");
        assert_eq!(
            graph["adjacency"][0]["neighbors"].as_array().unwrap().len(),
            2
        );
        let cli = Command::new(EXE)
            .current_dir(root)
            .args([
                "inspect",
                path,
                "--query",
                r#"{"kind":"features","type":"pattern","unique":true}"#,
                "--json",
            ])
            .output()
            .unwrap();
        assert!(cli.status.success());
        let cli: Json = serde_json::from_slice(&cli.stdout).unwrap();
        assert_eq!(cli["features"][0]["centers"], pattern["centers"]);
        for invalid in [
            json!({"kind":"features","limit":129}),
            json!({"kind":"adjacency","face":99999}),
            json!({"kind":"features","type":"hole","unique":true}),
        ] {
            let bad = m.call("inspect", json!({"file":path,"query":invalid}));
            assert_eq!(bad["revision"], 1);
            assert_eq!(bad["state_changed"], false);
        }
        if path.ends_with("step") {
            source_pattern = pattern.clone();
        }
        fs::write(root.join(path), b"changed after read").unwrap();
        assert_eq!(m.call("inspect", args)["error"]["code"], "E_ASSET_CHANGED");
    }
    // Only the measured values are transferred. The new design has no file dependency.
    let p = &source_pattern;
    let dir = &p["start_direction"];
    let phase = dir[1]
        .as_f64()
        .unwrap()
        .atan2(dir[0].as_f64().unwrap())
        .to_degrees();
    let plate = format!(
        "param d={};param pcd={};part mate=box(110,110,8)|hole(d=d,at=radial({},r=pcd/2,angle={phase}))",
        p["diameter"], p["pcd"], p["count"]
    );
    let new = m.call("eval", json!({"code":plate}));
    assert_eq!(new["revision"], 2, "{new}");
    assert!(
        (new["parts"]["mate"]["volume"].as_f64().unwrap()
            - 8. * (110. * 110. - 6. * 16. * std::f64::consts::PI))
            .abs()
            < 1e-5
    );
    stop_test_worker(&m);
    let read = json!({"query":{"kind":"features","type":"pattern"}});
    assert_eq!(m.call("inspect", read.clone())["error"]["code"], "E_KERNEL");
    let recovered = m.call("inspect", read);
    for center in p["centers"].as_array().unwrap() {
        assert!(
            recovered["features"][0]["centers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|q| (0..2)
                    .all(|i| (center[i].as_f64().unwrap() - q[i].as_f64().unwrap()).abs() < 1e-6))
        );
    }
    assert_eq!(m.call("tx", json!({"action":"undo"}))["revision"], 3);
    assert_eq!(
        m.call("inspect", json!({"query":query}))["counts"],
        local["counts"]
    );
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"before"}))["revision"],
        4
    );
}

#[test]
fn external_members_are_scoped_and_never_require_an_active_design() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut source = Mcp::new(root);
    let src = "part a=box(30,30,10)|hole(d=5,depth=3);part b=cyl(4,7,at=(40,0,0))";
    let file = root.join("two.brep");
    assert_eq!(
        source.call("eval", json!({"code":src,"out":[file]}))["revision"],
        1
    );
    let mut reader = Mcp::new(root);
    let summary = reader.call("inspect", json!({"file":file}));
    assert_eq!(summary["asset"]["solids"], 2);
    let q = json!({"kind":"features","type":"hole"});
    let bad = reader.call("inspect", json!({"file":file,"query":q}));
    assert_eq!(bad["error"]["selection"]["candidate_count"], 2);
    let mut holes = 0;
    for i in 1..=2 {
        let r = reader.call("inspect", json!({"file":file,"query":q,"member":i}));
        assert_eq!(r["revision"], 0);
        holes += r["total"].as_u64().unwrap();
        if r["total"] == 1 {
            assert_eq!(r["features"][0]["kind"], "blind");
        }
    }
    assert_eq!(holes, 1);
    assert!(reader.call("inspect", json!({}))["error"].is_object());
}

#[test]
fn shells_and_lofted_passages_survive_exchange_and_failed_edits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    for (topic, signature) in [
        ("profiles", "holes?"),
        ("features", "shell(t,open?,side?,tag?)"),
        ("selectors", "faces(normal?"),
    ] {
        let help = m.call("inspect", json!({"topic":topic}));
        assert!(help["spec"].as_str().unwrap().contains(signature), "{help}");
    }
    let tray = include_str!("../../../examples/shell-tray.iforge");
    let twin = include_str!("../../../examples/twin-reducer.iforge");
    let first = m.call("eval", json!({"code":tray,"out":["tray.step","tray.brep"]}));
    assert_eq!(first["revision"], 1, "{first}");
    m.call("tx", json!({"action":"checkpoint","tag":"housing"}));
    let second = m.call("eval", json!({"code":twin}));
    assert_eq!(second["revision"], 2, "{second}");
    let edit=m.call("eval",json!({"set":{"height":48,"outlet":3.5,"pitch":20},"out":["adapter.step","adapter.brep","adapter.iforge"]}));
    assert_eq!(edit["revision"], 3, "{edit}");
    let volume = std::f64::consts::PI
        * 16.
        * (24. * 24. + 24. * 18. + 18. * 18. - 2. * (36. + 21. + 3.5 * 3.5));
    let read = m.call("inspect", json!({"part":"reducer"}));
    let reducer = &read["parts"]["reducer"];
    assert!((reducer["volume"].as_f64().unwrap() / volume - 1.).abs() < 1e-6);
    for (name, stock, wires, z) in [
        ("tray", &first["parts"]["tray"], 2, 26.),
        ("adapter", reducer, 3, 48.),
    ] {
        for ext in ["step", "brep"] {
            let file = format!("{name}.{ext}");
            let data=m.call("inspect",json!({"file":file,"query":{"kind":"faces","normal":"z","wires":wires,"z":z,"unique":true}}));
            assert_eq!(data["count"], 1, "{data}");
            assert_eq!(data["revision"], 3);
            let summary = &data["members"][0]["summary"];
            for key in ["volume", "area"] {
                assert!(
                    (summary[key].as_f64().unwrap() / stock[key].as_f64().unwrap() - 1.).abs()
                        < 1e-6
                );
            }
            for axis in 0..3 {
                assert!(
                    (summary["size"][axis].as_f64().unwrap()
                        - stock["size"][axis].as_f64().unwrap())
                    .abs()
                        <= 0.001
                );
            }
        }
    }
    let cli = Command::new(EXE)
        .current_dir(root)
        .args(["lint", "adapter.iforge", "--json"])
        .output()
        .unwrap();
    assert!(cli.status.success());
    let cli: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(cli["parts"]["reducer"], *reducer);
    for bad in [
        twin.replace("[left_out,right_out]", "[right_out,left_out]"),
        "part p=box(24,16,20)|shell(9)".into(),
    ] {
        let result = m.call("eval", json!({"code":bad,"out":["failed.step"]}));
        assert_eq!(result["state_changed"], false, "{result}");
        assert_eq!(result["revision"], 3);
        assert!(!root.join("failed.step").exists());
    }
    assert_eq!(m.call("tx", json!({"action":"undo"}))["revision"], 4);
    assert_eq!(m.call("inspect", json!({}))["parts"], second["parts"]);
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"housing"}))["revision"],
        5
    );
    assert_eq!(m.call("inspect", json!({}))["parts"], first["parts"]);
}

#[test]
fn assembly_edits_export_and_replay_preserve_only_committed_occurrences() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src = include_str!("../../../examples/fixture.iforge");
    let help = m.call("inspect", json!({"topic":"assembly"}));
    assert!(
        help["spec"]
            .as_str()
            .unwrap()
            .contains("mate_plane(a,b,da,db,pa?,pb?,offset?,flip?)")
    );
    let first = m.call("eval", json!({"code":src}));
    assert_eq!(first["assembly"]["dof"], 2, "{first}");
    m.call("tx", json!({"action":"checkpoint","tag":"seated"}));
    let edit = m.call(
        "eval",
        json!({"set":{"lift":4},"out":["fixture.step","fixture.brep","fixture.iforge"]}),
    );
    assert_eq!(edit["rebuilt"], json!([]), "{edit}");
    assert_eq!(edit["assembly"]["changed_instances"], json!(["pin_b"]));
    let query = json!({"query":{"kind":"assembly"}});
    let info = m.rpc("tools/call", json!({"name":"inspect","arguments":query}));
    let summary = info["content"][0]["text"].as_str().unwrap();
    assert!(
        summary.contains("DOF=2 drift=0")
            && summary.contains("pin_b: dowel #47BEA5")
            && !summary.contains("rank_gain"),
        "{summary}"
    );
    let valid = &info["structuredContent"];
    assert_eq!(valid["mates"]["bore_b"]["rank_gain"], 4);
    assert_eq!(
        valid["instances"]["pin_b"]["color_rgb"],
        json!([71, 190, 165])
    );
    let step = fs::read_to_string(dir.path().join("fixture.step")).unwrap();
    assert_eq!(step.matches("COLOUR_RGB(").count(), 3);
    assert_eq!(step.matches("STYLED_ITEM(").count(), 3);
    assert!(
        (valid["instances"]["pin_b"]["pose"]["origin"][2]
            .as_f64()
            .unwrap()
            - 4.)
            .abs()
            < 1e-6
    );
    for file in ["fixture.step", "fixture.brep"] {
        let facts = m.call("inspect", json!({"file":file}));
        assert_eq!(facts["asset"]["solids"], 3, "{facts}");
        for id in ["base", "pin_a", "pin_b"] {
            let c = &m.call("inspect", json!({"part":id}))["parts"][id]["centroid"];
            assert!(
                facts["members"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(
                        |part| (0..3).all(|k| (part["summary"]["centroid"][k].as_f64().unwrap()
                            - c[k].as_f64().unwrap())
                        .abs()
                            < 0.001)
                    )
            );
        }
    }
    let single = m.call("export", json!({"paths":["single.brep"],"part":"pin_b"}));
    assert_eq!(single["exports"], json!(["single.brep"]));
    assert_eq!(
        m.call("inspect", json!({"file":"single.brep"}))["asset"]["solids"],
        1
    );
    assert!(
        m.call(
            "inspect",
            json!({"file":"single.brep","query":{"kind":"assembly"}})
        )["error"]
            .is_object()
    );
    let bad = m.call(
        "eval",
        json!({"code":format!("{src}\nmate jam=mate_offset(base,pin_b,z,7)")}),
    );
    assert_eq!(bad["error"]["code"], "E_ASSEMBLY_CONFLICT", "{bad}");
    assert_eq!(bad["error"]["assembly"]["mates"], json!(["jam", "seat_b"]));
    assert_eq!(bad["state_changed"], false);
    stop_test_worker(&m);
    let failed = m.call("eval", json!({"set":{"lift":10}}));
    assert_eq!(failed["error"]["code"], "E_KERNEL");
    assert_eq!(failed["revision"], 2);
    assert_eq!(&m.call("inspect", query.clone()), valid);
    assert_eq!(m.call("tx", json!({"action":"undo"}))["revision"], 3);
    assert_eq!(m.call("inspect", query.clone())["params"]["lift"], 0.);
    assert_eq!(
        m.call("eval", json!({"file":"fixture.iforge"}))["params"]["lift"],
        4.
    );
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"seated"}))["revision"],
        5
    );
    assert_eq!(m.call("inspect", query)["params"]["lift"], 0.);
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args([
            "inspect",
            "fixture.iforge",
            "--part",
            "pin_b",
            "--query",
            r#"{"kind":"assembly"}"#,
            "--json",
        ])
        .output()
        .unwrap();
    assert!(cli.status.success());
    let data: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(data["instances"].as_object().unwrap().len(), 1);
    assert_eq!(data["instances"]["pin_b"], valid["instances"]["pin_b"]);
}

#[test]
fn read_machined_insert_and_size_an_independent_guide() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    let help = m.call("inspect", json!({"topic":"inspection"}));
    assert!(help["spec"].as_str().unwrap().contains("subtype"));
    let src = include_str!("../../../examples/machined-insert.iforge");
    let result = m.call(
        "eval",
        json!({"code":src,"out":["insert.step","insert.brep"]}),
    );
    assert_eq!(result["revision"], 1, "{result}");
    let mut slot = Json::Null;
    for path in ["insert.step", "insert.brep"] {
        let result=m.rpc("tools/call",json!({"name":"inspect","arguments":{"file":path,"query":{"kind":"features","detail":true}}}));
        let data = &result["structuredContent"];
        assert_eq!(data["revision"], 1);
        assert_eq!(data["counts"]["hole"], 6);
        assert_eq!(data["counts"]["slot"], 2);
        assert_eq!(data["counts"]["pattern"], 2);
        let text = result["content"][0]["text"].as_str().unwrap();
        for label in [
            "counterbore",
            "countersink",
            "82°",
            "head=Ø10×4",
            "obround slot 32×8",
            "rectangular slot 20×10",
            "polygonal pocket",
        ] {
            assert_eq!(text.matches(label).count(), 1, "{text}");
        }
        assert!(text.len() < 550 && !text.contains("evidence"), "{text}");
        let items = data["features"].as_array().unwrap();
        slot = items
            .iter()
            .find(|f| f["kind"] == "obround")
            .unwrap()
            .clone();
        assert_eq!(slot["evidence"]["contour"].as_array().unwrap().len(), 4);
        let cli=Command::new(EXE).current_dir(root).args(["inspect",path,"--query",r#"{"kind":"features","type":"slot","subtype":"obround","unique":true,"detail":true}"#,"--json"]).output().unwrap();
        assert!(cli.status.success());
        let report: Json = serde_json::from_slice(&cli.stdout).unwrap();
        assert_eq!(report["features"][0], slot);
        assert_eq!(report["total"], 1);
        remove_fixture(root.join(path));
    }
    // Use measured diameter and cap centers to verify clearance at both limits.
    let centers = slot["centers"].as_array().unwrap();
    let code = format!(
        "{src}\nparam gap=0.2;param dx={};part slider=cyl(d={}-2*gap,h={}+4,at=(dx,{},0))",
        centers[0][0], slot["width"], slot["depth"], centers[0][1]
    );
    let built = m.call("eval", json!({"code":code}));
    assert_eq!(built["revision"], 2, "{built}");
    let check = json!({"query":{"kind":"interference","a":"insert","b":"slider"}});
    for i in 0..2 {
        if i == 1 {
            let changed = m.call("eval", json!({"set":{"dx":centers[1][0]}}));
            assert_eq!(changed["parts"].as_object().unwrap().len(), 1, "{changed}");
            assert!(changed["parts"]["slider"].is_object());
        }
        let r = m.call("inspect", check.clone());
        assert_eq!(r["state"], "separated", "{r}");
        assert!((r["distance"].as_f64().unwrap() - 0.2).abs() < 0.001);
    }
}

#[test]
fn projected_components_follow_edits_and_recover_in_real_worker() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src = include_str!("../../../examples/projected-cover.iforge");
    let q = json!({"query":{"kind":"sketch","name":"profile"}});
    let first = m.call("eval", json!({"code":src}));
    assert_eq!(
        first["sketch_solve"]["cover"]["reused_components"], 0,
        "{first}"
    );
    m.call("tx", json!({"action":"checkpoint","tag":"before"}));
    let changed = m.call("eval", json!({"set":{"outlet":14,"pitch":48}}));
    let stats = &changed["sketch_solve"]["cover"];
    assert!(
        stats["reused_components"].as_u64().unwrap() > 0
            && stats["solved_components"].as_u64().unwrap() > 0,
        "{changed}"
    );
    let after = m.call("inspect", q.clone());
    assert_eq!(after["ready"], true);
    assert_eq!(after["curves"]["port"]["projected"], true);
    assert!((after["points"]["b"]["xy"][0].as_f64().unwrap() - 24.).abs() < 1e-6);
    assert!((after["curves"]["flow"]["radius"].as_f64().unwrap() - 7.).abs() < 1e-6);
    let broken = m.call(
        "eval",
        json!({"code":src.replace("from=port,z=0","from=port")}),
    );
    assert_eq!(broken["error"]["code"], "E_SELECTION", "{broken}");
    assert_eq!(broken["error"]["selection"]["candidate_count"], 2);
    assert_eq!(broken["state_changed"], false);
    stop_test_worker(&m);
    assert_eq!(
        m.call("eval", json!({"set":{"gap":22}}))["error"]["code"],
        "E_KERNEL"
    );
    assert_eq!(m.call("inspect", q.clone()), after);
    let moved = m.call("eval", json!({"set":{"gap":15}}));
    assert_eq!(
        moved["sketch_solve"]["cover"]["solved_components"], 0,
        "{moved}"
    );
    assert_eq!(moved["parts"].as_object().unwrap().len(), 1);
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"before"}))["revision"],
        4
    );
    let restored = m.call("inspect", q);
    assert!((restored["points"]["b"]["xy"][0].as_f64().unwrap() - 22.).abs() < 1e-6);
    assert!((restored["curves"]["flow"]["radius"].as_f64().unwrap() - 6.).abs() < 1e-6);
}

#[test]
fn tilted_aperture_survives_exchange_edits_and_rollback_in_real_worker() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src = include_str!("../../../examples/elliptic-aperture.iforge");
    let first = m.call("eval", json!({"code":src}));
    assert_eq!(first["revision"], 1, "{first}");
    m.call("tx", json!({"action":"checkpoint","tag":"initial"}));
    let edit = m.call("eval",json!({"set":{"tilt":60,"bore":24,"height":7},"part":"plate","out":["plate.step","plate.brep"]}));
    assert_eq!(edit["revision"], 2, "{edit}");
    assert!(
        edit["sketch_solve"]["plate"]["reused_components"]
            .as_u64()
            .unwrap()
            > 0
    );
    let want = 7. * std::f64::consts::PI * (42. * 26. - 12. * 6. - 25.);
    let q = json!({"query":{"kind":"sketch","name":"outline"}});
    let response = m.rpc("tools/call", json!({"name":"inspect","arguments":q}));
    let text = response["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("window semi-axes=12×6 mm") && !text.contains("equations"),
        "{text}"
    );
    let sketch = response["structuredContent"].clone();
    assert_eq!(sketch["ready"], true, "{sketch}");
    for name in ["window", "ref"] {
        let e = &sketch["curves"][name];
        assert_eq!(e["kind"], "ellipse");
        assert!((e["minor_radius"].as_f64().unwrap() - 6.).abs() < 1e-6);
    }
    for mut args in [
        json!({"part":"plate"}),
        json!({"file":"plate.step"}),
        json!({"file":"plate.brep"}),
    ] {
        args["query"] = json!({"kind":"adjacency"});
        let r = m.call("inspect", args.clone());
        assert_eq!(r["revision"], 2, "{r}");
        let ellipses = r["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|edge| edge["kind"] == "ellipse")
            .collect::<Vec<_>>();
        assert_eq!(ellipses.len(), 4, "{args}: {}", r["edges"]);
        for (major, minor) in [(42., 26.), (12., 6.)] {
            let matching = ellipses
                .iter()
                .filter(|e| {
                    (e["major_radius"].as_f64().unwrap() - major).abs() < 1e-6
                        && (e["minor_radius"].as_f64().unwrap() - minor).abs() < 1e-6
                        && (e["major_direction"][0].as_f64().unwrap().abs() - 1.).abs() < 1e-6
                        && (e["sweep_param_deg"].as_f64().unwrap() - 360.).abs() < 1e-6
                })
                .count();
            assert_eq!(matching, 2, "{args}: {ellipses:?}");
        }
        let summary = if args.get("file").is_some() {
            &r["members"][0]["summary"]
        } else {
            &edit["parts"]["plate"]
        };
        assert!((summary["volume"].as_f64().unwrap() / want - 1.).abs() < 1e-6);
    }
    let bad = m.call("eval", json!({"set":{"outer":20}}));
    assert_eq!(bad["error"]["code"], "E_SKETCH_DEGENERATE", "{bad}");
    assert_eq!(bad["state_changed"], false);
    assert_eq!(m.call("inspect", q), sketch);
    let reset = m.call("eval", json!({"set":{"tilt":0}}));
    assert_eq!(reset["revision"], 3, "{reset}");
    m.call("tx", json!({"action":"rollback","tag":"initial"}));
    assert_eq!(m.call("inspect", json!({}))["parts"], first["parts"]);
}

#[test]
fn measured_elliptic_window_drives_colored_fixture_without_external_dependency() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    // Change the supplier model before measuring it: the fixture defaults won't fit.
    let source = include_str!("../../../examples/elliptic-aperture.iforge");
    let r = m.call(
        "eval",
        json!({"code":source,"set":{"tilt":55,"bore":25,"height":6},
        "part":"plate","out":["sample.step"]}),
    );
    assert_eq!(r["valid"], true, "{r}");
    let graph = m.call(
        "inspect",
        json!({"file":"sample.step","query":{"kind":"adjacency"}}),
    );
    let top = graph["adjacency"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "plane" && f["axis"][2] == 1.)
        .unwrap();
    let edges = graph["edges"].as_array().unwrap();
    let inner: Vec<_> = top["loops"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["outer"] == false)
        .filter_map(|w| {
            let id = w["edges"][0].as_i64()?.unsigned_abs();
            edges
                .iter()
                .find(|e| e["id"] == id && e["kind"] == "ellipse")
        })
        .collect();
    assert_eq!(inner.len(), 1);
    let port = inner[0];
    let measured = &graph["members"][0]["summary"];
    remove_fixture(dir.path().join("sample.step"));
    let fixture = include_str!("../../../examples/elliptic-fixture.iforge");
    let fit = m.call(
        "eval",
        json!({"code":fixture,"set":{"port_a":port["major_radius"],
        "port_b":port["minor_radius"],"t":measured["size"][2]},"out":["mated.step"]}),
    );
    assert_eq!(fit["assembly"]["instances"], 6, "{fit}");
    assert_eq!(fit["assembly"]["dof"], 4);
    assert!(
        (fit["parts"]["base"]["volume"].as_f64().unwrap() / measured["volume"].as_f64().unwrap()
            - 1.)
            .abs()
            < 1e-6
    );
    let step = fs::read_to_string(dir.path().join("mated.step")).unwrap();
    assert_eq!(step.matches("COLOUR_RGB(").count(), 6);
    let pose = json!({"query":{"kind":"assembly"}});
    let instances = m.call("inspect", pose.clone())["instances"].clone();
    let names = ["base", "liner", "pin_a", "pin_b", "pin_c", "pin_d"];
    for (i, a) in names.iter().enumerate() {
        for b in &names[i + 1..] {
            assert_ne!(instances[*a]["color_rgb"], instances[*b]["color_rgb"]);
            let check = m.call(
                "inspect",
                json!({"query":{"kind":"interference","a":a,"b":b}}),
            );
            assert_eq!(
                check["state"],
                if *a == "base" { "contact" } else { "separated" },
                "{check}"
            );
            assert_eq!(check["common_volume"], 0.);
        }
    }
    let lifted = m.call("eval", json!({"set":{"lift":12}}));
    assert_eq!(lifted["rebuilt"], json!([]), "{lifted}");
    assert_eq!(
        lifted["assembly"]["changed_instances"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let after = m.call("inspect", pose);
    for name in names {
        assert_eq!(
            after["instances"][name]["color_rgb"],
            instances[name]["color_rgb"]
        );
    }
}
#[test]
fn motion_is_read_only_across_sessions_worker_replay_and_cli() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src = include_str!("../../../examples/indexing-lever.iforge");
    fs::write(dir.path().join("lever.iforge"), src).unwrap();
    let help = m.call("inspect", json!({"topic":"motion"}));
    assert!(
        help["spec"]
            .as_str()
            .unwrap()
            .contains("revolute(a,b,fa?,fb?,angle?,angle_limit?)")
    );
    let build = m.call("eval", json!({"file":"lever.iforge","out":["before.step"]}));
    assert_eq!(build["revision"], 1);
    m.call("tx", json!({"action":"checkpoint","tag":"home"}));
    let current = m.call("inspect", json!({"query":{"kind":"assembly"}}));
    let args = json!({"query":{"kind":"motion","steps":9,"duration":2,"drives":[{"joint":"hinge","coordinate":"angle","from":0,"to":120}],"instances":["arm"],"pairs":[["arm","stop"]]}});
    let answer = m.rpc("tools/call", json!({"name":"inspect","arguments":args}));
    let text = answer["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("9 discrete samples")
            && text.contains("first penetrating #5")
            && text.len() < 190,
        "{text}"
    );
    let sample = &answer["structuredContent"];
    assert_eq!(sample["revision"], 1);
    assert!(sample.get("stale").is_none());
    assert_eq!(sample["frames"][5]["values"], json!([75.]));
    assert_eq!(sample["frames"][5]["time"], 1.25);
    let mut bad = args.clone();
    bad["query"]["steps"] = json!(129);
    let overflow = m.call("inspect", bad);
    assert_eq!(overflow["error"]["code"], "E_BUDGET");
    assert_eq!(overflow["state_changed"], false);
    let invalid = m.call("eval", json!({"set":{"swing":135}}));
    assert_eq!(invalid["error"]["code"], "E_JOINT_LIMIT");
    assert_eq!(invalid["state_changed"], false);
    assert!(
        m.call(
            "inspect",
            json!({"file":"before.step","query":args["query"]})
        )["error"]
            .is_object()
    );
    stop_test_worker(&m);
    let lost = m.call("inspect", args.clone());
    assert_eq!(lost["error"]["code"], "E_KERNEL");
    assert_eq!(lost["revision"], 1);
    assert_eq!(&m.call("inspect", args.clone()), sample);
    assert_eq!(
        m.call("inspect", json!({"query":{"kind":"assembly"}})),
        current
    );
    let change = m.call("eval", json!({"set":{"swing":50}}));
    assert_eq!(change["rebuilt"], json!([]));
    let mut over = args.clone();
    over["query"]["drives"][0]["to"] = json!(160);
    let scan = m.call("inspect", over);
    assert_eq!(scan["failed_ranges"], json!([[7, 8]]));
    assert_eq!(scan["revision"], 2);
    assert_eq!(m.call("tx", json!({"action":"undo"}))["revision"], 3);
    assert_eq!(m.call("inspect", json!({}))["params"]["swing"], 26.);
    m.call("eval", json!({"set":{"swing":0}}));
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"home"}))["revision"],
        5
    );
    assert_eq!(m.call("inspect", json!({}))["params"]["swing"], 26.);
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args([
            "inspect",
            "lever.iforge",
            "--query",
            &args["query"].to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(cli.status.success());
    let output: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(output["frames"], sample["frames"]);
}

#[test]
fn variable_sweep_survives_exchange_rejected_edits_and_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    let help = m.call("inspect", json!({"topic":"profiles"}));
    for name in [
        "station(profile,t,holes?)",
        "closed?",
        "guide?",
        "twist?",
        "smooth?",
    ] {
        assert!(help["spec"].as_str().unwrap().contains(name), "{help}");
    }
    let elbow = include_str!("../../../examples/tapered-elbow.iforge");
    let first = m.call("eval", json!({"code":elbow}));
    assert_eq!(first["revision"], 1, "{first}");
    m.call("tx", json!({"action":"checkpoint","tag":"elbow"}));
    let bad = m.call("eval", json!({"set":{"bend":4},"out":["bad.step"]}));
    assert_eq!(bad["state_changed"], false, "{bad}");
    assert_eq!(bad["revision"], 1);
    assert!(!root.join("bad.step").exists());
    let good = m.call(
        "eval",
        json!({"set":{"outlet":6,"bend":36},"out":["tube.step","tube.brep","tube.iforge"]}),
    );
    assert_eq!(good["revision"], 2, "{good}");
    let current = m.call("inspect", json!({"part":"reducer"}));
    assert_eq!(
        current["parts"]["reducer"]["volume"],
        good["parts"]["reducer"]["volume"]
    );
    let expected = std::f64::consts::PI.powi(2) * 18. * 1.5 * (9. + 6. - 1.5);
    for file in ["tube.step", "tube.brep"] {
        let r = m.call(
            "inspect",
            json!({"file":file,"query":{"kind":"faces","type":"plane","wires":2}}),
        );
        assert_eq!(r["revision"], 2);
        assert_eq!(r["count"], 2, "{r}");
        let summary = &r["members"][0]["summary"];
        assert!((summary["volume"].as_f64().unwrap() / expected - 1.).abs() < 1e-6);
        assert!(
            (summary["area"].as_f64().unwrap()
                / current["parts"]["reducer"]["area"].as_f64().unwrap()
                - 1.)
                .abs()
                < 1e-6
        );
        assert!(
            r["faces"]
                .as_array()
                .unwrap()
                .iter()
                .any(|cap| (cap["centroid"][2].as_f64().unwrap() - 36.).abs() < 0.001)
        );
    }
    let cli = Command::new(EXE)
        .current_dir(root)
        .args(["lint", "tube.iforge", "--json"])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{:?}", cli.stdout);
    let cli: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(cli["parts"], current["parts"]);
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"elbow"}))["revision"],
        3
    );
    assert_eq!(m.call("inspect", json!({}))["parts"], first["parts"]);
}

fn coordinates(p: &Json) -> [f64; 3] {
    std::array::from_fn(|i| p[i].as_f64().unwrap())
}
fn place_on(frame: Frame) -> String {
    let [rx, ry, rz] = frame.rotations();
    let [x, y, z] = frame.origin();
    format!(
        "rotate(x,{rx:.12})|rotate(y,{ry:.12})|rotate(z,{rz:.12})|move({x:.12},{y:.12},{z:.12})"
    )
}

// The adapter sees only the inspection results and an explicit clearance.
// It cannot consult the supplier's source, parameter names or operation tags.
fn mating_design(task: &str, summary: &Json, relation: &Json, gap: f64) -> String {
    let n = |x: &Json| x.as_f64().unwrap();
    let (body, placement) = match task {
        "shaft" => {
            let a = &summary["coaxial"][0];
            let end = a["outer_segments"].as_array().unwrap().last().unwrap();
            let start = n(&end["range"][0]);
            assert!(
                a["shoulders"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|s| (n(&s["position"]) - start).abs() < 0.001)
            );
            let frame =
                Frame::from_normal(coordinates(&a["origin"]), coordinates(&a["axis"])).unwrap();
            let span = n(&end["length"]) / 2.;
            let d = n(&end["diameter"]);
            let width = d + 16.;
            (
                format!("box({width},{width},{span},z0={start}+gap)|hole(d={d}+2*gap)"),
                place_on(frame),
            )
        }
        "flange" | "mount" => {
            let datum = summary["datums"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["id"] == relation["datum"])
                .unwrap();
            let frame = Frame::new(
                coordinates(&datum["origin"]),
                coordinates(&datum["u"]),
                coordinates(&datum["v"]),
            )
            .unwrap();
            let mut cuts = String::new();
            let (mut width, mut height) = (0f64, 0f64);
            for h in relation["members"].as_array().unwrap() {
                let (x, y) = (n(&h["uv"][0]), n(&h["uv"][1]));
                let d = n(&h["diameter"]);
                width = width.max(2. * x.abs() + d + 14.);
                height = height.max(2. * y.abs() + d + 14.);
                cuts.push_str(&format!("|hole(d={d}+2*gap,at=({x:.10},{y:.10}))"));
            }
            // The datum normal points into the inspected solid. The mate
            // belongs on the other side of its actual opening plane.
            (
                format!("box({width},{height},6,z0=-6-gap){cuts}"),
                place_on(frame),
            )
        }
        "carrier" => {
            let bosses = summary["repetitions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["feature_type"] == "boss")
                .unwrap();
            let p = &bosses["patterns"][0];
            let pitch = n(&p["pitch"]);
            let count = p["count"].as_u64().unwrap();
            let width = (count - 1) as f64 * pitch + 18.;
            let centers = (0..count)
                .map(|i| format!("({},0)", (i as f64 - (count - 1) as f64 / 2.) * pitch))
                .collect::<Vec<_>>()
                .join(",");
            let u = coordinates(&p["direction"]);
            let axis = coordinates(&bosses["axis"]);
            let center = along(
                coordinates(&p["origin"]),
                u,
                pitch * (count - 1) as f64 / 2.,
            );
            let frame = Frame::new(center, u, cross(axis, u)).unwrap();
            let d = n(&bosses["base"]["diameter"]);
            (
                format!("box({width},16,3,z0=gap)|hole(d={d}+2*gap,at=[{centers}])"),
                place_on(frame),
            )
        }
        "casing" => {
            // Locate a verified floor exit from the underside and size a stop
            // from the measured available height, not the nominal stock size.
            let z = n(&summary["members"][0]["summary"]["bbox"][0][2]);
            let sample = relation["samples"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| {
                    s["status"] == "verified"
                        && (n(&s["point"][2]) - z).abs() < 1e-6
                        && n(&s["direction"][2]) > 0.99
                        && n(&s["thickness"]) < n(&summary["size"][2]) / 2.
                })
                .max_by(|a, b| n(&a["thickness"]).total_cmp(&n(&b["thickness"])))
                .unwrap();
            let floor = n(&sample["exit_point"][2]);
            let depth = n(&summary["size"][2]) + z - floor;
            let bounds = &summary["members"][0]["summary"]["bbox"];
            let mid = |i: usize| (n(&bounds[0][i]) + n(&bounds[1][i])) / 2.;
            let (x, y) = (mid(0), mid(1));
            (
                format!("cyl(8,{depth}-gap,z0=0)"),
                format!("move({x},{y},{floor}+gap)"),
            )
        }
        _ => unreachable!(),
    };
    format!("param gap={gap};part mate={body}|{placement}")
}

#[test]
fn structure_drives_independent_mates_after_exchange_and_worker_loss() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut m = Mcp::new(root);
    let k = OcctKernel::new().unwrap();
    assert!(
        m.call("inspect", json!({"topic":"structure"}))["spec"]
            .as_str()
            .unwrap()
            .contains("min_sampled")
    );
    for (task, fixture) in [
        ("shaft", include_str!("../../../examples/shaft.iforge")),
        ("flange", include_str!("../../../examples/flange.iforge")),
        (
            "mount",
            include_str!("../../../examples/mixed-mount.iforge"),
        ),
        (
            "carrier",
            include_str!("../../../examples/repeated-bosses.iforge"),
        ),
        (
            "casing",
            include_str!("../../../examples/variable-casing.iforge"),
        ),
    ] {
        let pose = if task == "casing" {
            "|move(13,9,17)"
        } else {
            "|rotate(y,27)|rotate(z,19)|move(13,9,17)"
        };
        let built = m.call(
            "eval",
            json!({"code":format!("{fixture}{pose}"),"out":["supplier.step","supplier.brep"]}),
        );
        assert!(built.get("error").is_none(), "{built}");
        for (file, format) in [
            ("supplier.step", Format::Step),
            ("supplier.brep", Format::Brep),
        ] {
            let r = m.rpc(
                "tools/call",
                json!({"name":"inspect","arguments":{"file":file,"query":{"kind":"structure"}}}),
            );
            let text = r["content"][0]["text"].as_str().unwrap();
            assert!(
                text.contains("structure compact") && text.len() < 512,
                "{text}"
            );
            let data = &r["structuredContent"];
            assert!(data.get("params").is_none());
            let followup =
                |q: Json| json!({"file":file,"sha256":data["asset"]["sha256"],"query":q});
            let detail = match task {
                "mount" | "flange" => {
                    let q = json!({"kind":"relations","type":"hole_system","unique":true});
                    m.call("inspect", followup(q))["relations"][0].clone()
                }
                "casing" => m.call("inspect", followup(json!({"kind":"thickness"}))),
                _ => Json::Null,
            };
            let code = mating_design(task, data, &detail, 0.25);
            let mate = m.call(
                "eval",
                json!({"code":code,"out":["mate.iforge","mate.brep"]}),
            );
            assert!(mate.get("error").is_none(), "{task}: {code} {mate}");
            let reference = k.read(&root.join(file), format).unwrap();
            let designed = k.read(&root.join("mate.brep"), Format::Brep).unwrap();
            let gap = k.distance(&reference, &designed).unwrap();
            assert!((gap - 0.25).abs() < 0.001, "{task} {gap} {code}");
            assert_eq!(k.overlap(&reference, &designed).unwrap().0, 0.);
            if task != "casing" {
                let holes = m.call(
                    "inspect",
                    json!({"query":{"kind":"relations","type":"hole_system","unique":true}}),
                );
                let system = &holes["relations"][0];
                let actual = system["members"].as_array().unwrap();
                let number = |x: &Json| x.as_f64().unwrap();
                let mut expected = Vec::new();
                let axis = match task {
                    "shaft" => {
                        let shaft = &data["coaxial"][0];
                        let axis = coordinates(&shaft["axis"]);
                        let seg = shaft["outer_segments"].as_array().unwrap().last().unwrap();
                        let start = along(
                            coordinates(&shaft["origin"]),
                            axis,
                            number(&seg["range"][0]),
                        );
                        expected.push((start, number(&seg["diameter"])));
                        axis
                    }
                    "carrier" => {
                        let bosses = data["repetitions"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|r| r["feature_type"] == "boss")
                            .unwrap();
                        let pattern = &bosses["patterns"][0];
                        for i in 0..pattern["count"].as_u64().unwrap() {
                            let pt = along(
                                coordinates(&pattern["origin"]),
                                coordinates(&pattern["direction"]),
                                i as f64 * number(&pattern["pitch"]),
                            );
                            expected.push((pt, number(&bosses["base"]["diameter"])));
                        }
                        coordinates(&bosses["axis"])
                    }
                    _ => {
                        for h in detail["members"].as_array().unwrap() {
                            expected.push((coordinates(&h["center"]), number(&h["diameter"])));
                        }
                        coordinates(&detail["axis"]).map(|x| -x)
                    }
                };
                let drilled = coordinates(&system["axis"]);
                assert!(norm(cross(axis, drilled)) < 1e-6);
                assert_eq!(actual.len(), expected.len());
                for (origin, diameter) in expected {
                    assert!(
                        actual.iter().any(|h| {
                            let delta = sub(coordinates(&h["center"]), origin);
                            let t = dot(delta, axis);
                            let other = t + dot(drilled, axis) * number(&h["depth"]);
                            norm(cross(delta, axis)) < 0.001
                                && (t.min(other) - 0.25).abs() < 0.001
                                && (number(&h["diameter"]) - diameter - 0.5).abs() < 0.001
                        }),
                        "{task}: {origin:?} {actual:?}"
                    );
                }
            }
            remove_fixture(root.join(file));
            let reload = m.call(
                "eval",
                json!({"file":"mate.iforge","set":{"gap":0.5},"out":["edited.step"]}),
            );
            assert!(reload.get("error").is_none(), "{reload}");
            if file.ends_with("brep") {
                let q = json!({"query":{"kind":"structure"}});
                let before = m.call("inspect", q.clone());
                stop_test_worker(&m);
                assert_eq!(m.call("inspect", q.clone())["error"]["code"], "E_KERNEL");
                let after = m.call("inspect", q);
                assert_eq!(after["revision"], before["revision"]);
                assert_eq!(after["hole_systems"], before["hole_systems"]);
                assert_eq!(after["size"], before["size"]);
            }
        }
    }
}

#[test]
fn agent_scene_candidates_are_executable_across_cli_mcp_and_worker_replay() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let code = "param d=4;part block=box(30,20,10)|hole(d=d,at=[(-7,0),(7,0)]);instance p=place(block,at=(5,6,7),axis=(1,2,3),angle=23);mate fixed=ground(p)";
    let built = m.call(
        "eval",
        json!({"code":code,"out":["scene.iforge","scene.step"]}),
    );
    assert!(built.get("error").is_none(), "{built}");
    let response = m.rpc(
        "tools/call",
        json!({"name":"inspect","arguments":{"query":{"kind":"scene"}}}),
    );
    assert_eq!(response["isError"], false, "{response}");
    assert!(
        response["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("scene 1 objects")
    );
    let original = response["structuredContent"].clone();
    assert_eq!(original["relationships"][0]["id"], "fixed");
    let candidate = original["objects"]["p"]["semantic_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "cylindrical_axis")
        .unwrap();
    assert_eq!(candidate["resolution"]["count"], 2);
    let selected = m.call(
        "inspect",
        json!({"part":"p","query":candidate["refined_selector"]}),
    );
    assert_eq!(selected["count"], 1);
    assert_eq!(selected["revision"], original["revision"]);
    let invalid = m.call("inspect", json!({"query":{"kind":"scene","unique":true}}));
    assert!(invalid.get("error").is_some());
    assert_eq!(invalid["state_changed"], false);
    let external = m.call(
        "inspect",
        json!({"file":"scene.step","query":{"kind":"scene"}}),
    );
    assert!(external.get("error").is_some());
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args([
            "inspect",
            "scene.iforge",
            "--query",
            "{\"kind\":\"scene\"}",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{cli:?}");
    let data: Json = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(data["objects"], original["objects"]);
    assert_eq!(data["relationships"], original["relationships"]);
    // Replay is source-based; a killed worker must not commit the next edit.
    stop_test_worker(&m);
    let lost = m.call("eval", json!({"set":{"d":5}}));
    assert_eq!(lost["error"]["code"], "E_KERNEL");
    assert_eq!(lost["state_changed"], false);
    let replayed = m.call("inspect", json!({"query":{"kind":"scene"}}));
    assert_eq!(replayed, original);
}

#[test]
fn named_relative_datums_survive_save_reload_cli_and_worker_replay() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let guide = m.call("inspect", json!({"topic":"profiles"}));
    for signature in [
        "datum_relative(base,offset?,axis?,angle?)",
        "datum_align(local,target)",
    ] {
        assert!(guide["spec"].as_str().unwrap().contains(signature));
    }
    let code = include_str!("../../../examples/relative_datums.iforge");
    let built = m.call(
        "eval",
        json!({"code":code,"out":["named.iforge","named.step"]}),
    );
    assert!(built.get("error").is_none(), "{built}");
    assert_eq!(
        fs::read_to_string(dir.path().join("named.iforge")).unwrap(),
        code
    );
    let response = m.rpc(
        "tools/call",
        json!({"name":"inspect","arguments":{"query":{"kind":"scene"}}}),
    );
    assert_eq!(response["isError"], false, "{response}");
    let text = response["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("4 source datums"), "{text}");
    assert!(text.contains("consumer-space"));
    assert!(text.contains("not a dynamic constraint"));
    let original = response["structuredContent"].clone();
    assert_eq!(
        original["source_datums"]["entries"]["placement"]["operation"],
        "datum_align"
    );
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args([
            "inspect",
            "named.iforge",
            "--query",
            "{\"kind\":\"scene\"}",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{cli:?}");
    let data: Json = serde_json::from_slice(&cli.stdout).unwrap();
    for field in ["objects", "relationships", "source_datums"] {
        assert_eq!(data[field], original[field], "{field}");
    }
    let edited = m.call("eval", json!({"set":{"reach":19}}));
    assert!(edited.get("error").is_none(), "{edited}");
    let changed = m.call("inspect", json!({"query":{"kind":"scene"}}));
    assert_eq!(
        changed["source_datums"]["entries"]["target"]["frame"]["origin"],
        json!([30., 39., 10.])
    );
    let reloaded = m.call("eval", json!({"file":"named.iforge"}));
    assert!(reloaded.get("error").is_none(), "{reloaded}");
    let restored = m.call("inspect", json!({"query":{"kind":"scene"}}));
    assert_eq!(restored["objects"], original["objects"]);
    assert_eq!(restored["source_datums"], original["source_datums"]);
    // Recovery must use the saved source, not an in-memory native datum cache.
    stop_test_worker(&m);
    let lost = m.call("eval", json!({"set":{"reach":23}}));
    assert_eq!(lost["error"]["code"], "E_KERNEL");
    assert_eq!(lost["state_changed"], false);
    let replayed = m.call("inspect", json!({"query":{"kind":"scene"}}));
    assert_eq!(replayed, restored);
}

#[test]
fn datum_depth_budget_is_independent_of_names_and_consumers_in_worker() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    for levels in [128, 129] {
        let frame = format!(
            "{}datum((1,0,0),space=world){}",
            "datum_relative(".repeat(levels - 1),
            ")".repeat(levels - 1)
        );
        let code = format!("part p=box(1,2,3);instance i=place(p,frame={frame})");
        let r = m.call("eval", json!({"code":code}));
        if levels == 128 {
            assert_eq!(r["valid"], true, "{r}");
        } else {
            assert_eq!(r["error"]["code"], "E_BUDGET", "{r}");
        }
    }
    for reverse in [false, true] {
        let key = |i| {
            if reverse {
                format!("d{:03}", 128 - i)
            } else {
                format!("d{i:03}")
            }
        };
        let mut src = format!("part block=box(2,3,4);let {}=datum((1,0,0));", key(0));
        for i in 1..128 {
            src += &format!("let {}=datum_relative({});", key(i), key(i - 1));
        }
        src += &format!(
            "instance a=place(block,frame={0});instance b=place(block);mate fix=ground(a);mate j=prismatic(a,b,fa={0},travel=3)",
            key(127)
        );
        let response = m.call("eval", json!({"code":src}));
        assert_eq!(response["valid"], true, "{response}");
        let failed = m.call(
            "eval",
            json!({"code":format!("{src};let extra=datum_relative({})",key(127))}),
        );
        assert_eq!(failed["error"]["code"], "E_BUDGET", "{failed}");
        assert_eq!(failed["revision"], response["revision"]);
    }
    let mut long = String::from("part block=box(1,2,3);let d0000=datum((0,0,0));");
    for i in 1..=3000 {
        long += &format!("let d{i:04}=datum_relative(d{:04});", i - 1);
    }
    long += "instance a=place(block,frame=d3000)";
    let failed = m.call("eval", json!({"code":long}));
    assert_eq!(failed["error"]["code"], "E_BUDGET", "{failed}");
    let active = m.call("inspect", json!({"query":"datums"}));
    assert_eq!(active["total"], 128, "{active}");
}

#[test]
fn datum_graph_warnings_and_projection_are_visible_across_protocols() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let code = "param reach=9;part p=box(2,3,4);let f=datum((reach,0,0),space=part,owner=p);instance a=place(p,frame=f);mate fix=ground(a)";
    let r = m.rpc(
        "tools/call",
        json!({"name":"eval","arguments":{"code":code,"out":["d.iforge"]}}),
    );
    assert_eq!(r["isError"], false);
    assert!(
        r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("W_DATUM_SPACE_MISMATCH")
    );
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args(["eval", "d.iforge"])
        .output()
        .unwrap();
    assert!(cli.status.success());
    assert!(String::from_utf8_lossy(&cli.stderr).contains("W_DATUM_SPACE_MISMATCH"));
    for q in [
        json!({"kind":"datums","instance":"a"}),
        json!({"kind":"dependencies","name":"f"}),
    ] {
        let data = m.call("inspect", json!({"query":q}));
        assert!(data["schema"].is_string(), "{data}");
        let cli = Command::new(EXE)
            .current_dir(dir.path())
            .args(["inspect", "d.iforge", "--query", &q.to_string(), "--json"])
            .output()
            .unwrap();
        assert!(cli.status.success());
        assert_eq!(serde_json::from_slice::<Json>(&cli.stdout).unwrap(), data);
    }
    let delta = m.call("eval", json!({"set":{"reach":13}}));
    assert_eq!(
        delta["datum_warnings"],
        r["structuredContent"]["datum_warnings"]
    );
    let q = json!({"query":{"kind":"datums","instance":"a"}});
    let original = m.call("inspect", q.clone());
    stop_test_worker(&m);
    assert_eq!(
        m.call("eval", json!({"set":{"reach":18}}))["error"]["code"],
        "E_KERNEL"
    );
    assert_eq!(m.call("inspect", q), original);
}

#[test]
fn bound_interfaces_are_reselected_across_protocols_and_worker_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src = include_str!("../../../examples/bound_interfaces.iforge");
    let built = m.call("eval", json!({"code":src,"out":["binding.iforge"]}));
    assert_eq!(built["valid"], true, "{built}");
    assert_eq!(
        fs::read_to_string(dir.path().join("binding.iforge")).unwrap(),
        src
    );
    let candidates = json!({"kind":"interfaces","definition":"housing"});
    let frames = json!({"kind":"datums","instance":"installed"});
    for (query, phrase) in [
        (&candidates, "datum_axis(housing,faces("),
        (&frames, "datum_plane explicit_u"),
    ] {
        let r = m.rpc(
            "tools/call",
            json!({"name":"inspect","arguments":{"query":query}}),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert!(
            r["content"][0]["text"].as_str().unwrap().contains(phrase),
            "{r}"
        );
        let cli = Command::new(EXE)
            .current_dir(dir.path())
            .args([
                "inspect",
                "binding.iforge",
                "--query",
                &query.to_string(),
                "--json",
            ])
            .output()
            .unwrap();
        assert!(cli.status.success(), "{cli:?}");
        assert_eq!(
            serde_json::from_slice::<Json>(&cli.stdout).unwrap(),
            r["structuredContent"]
        );
    }
    let q = json!({"query":frames});
    let original = m.call("inspect", q.clone());
    m.call("tx", json!({"action":"checkpoint","tag":"initial"}));
    let edit = m.call("eval", json!({"set":{"height":36,"bore_d":8}}));
    assert_eq!(edit["revision"], 2, "{edit}");
    let updated = m.call("inspect", q.clone());
    assert_eq!(
        updated["entries"]["bore"]["binding"]["evidence"]["radius"],
        4.
    );
    let rejected = m.call(
        "eval",
        json!({"code":src.replace("radius=bore_d/2","radius=99")}),
    );
    assert_eq!(rejected["error"]["code"], "E_SELECTION", "{rejected}");
    assert_eq!(rejected["state_changed"], false);
    assert_eq!(m.call("inspect", q.clone()), updated);
    stop_test_worker(&m);
    let lost = m.call("eval", json!({"set":{"height":22}}));
    assert_eq!(lost["error"]["code"], "E_KERNEL");
    assert_eq!(m.call("inspect", q.clone()), updated);
    assert_eq!(
        m.call("tx", json!({"action":"rollback","tag":"initial"}))["revision"],
        3
    );
    assert_eq!(m.call("inspect", q.clone())["entries"], original["entries"]);
    assert_eq!(m.call("tx", json!({"action":"undo"}))["revision"], 4);
    assert_eq!(m.call("inspect", q.clone())["entries"], updated["entries"]);
    assert_eq!(m.call("tx", json!({"action":"reset"}))["active"], false);
    assert!(m.call("inspect", q.clone())["error"].is_object());
    assert_eq!(
        m.call("eval", json!({"file":"binding.iforge"}))["valid"],
        true
    );
    assert_eq!(m.call("inspect", q)["entries"], original["entries"]);
}

#[test]
fn sketch_world_and_compact_interfaces_agree_in_cli_mcp_and_after_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let mut m = Mcp::new(dir.path());
    let src="let s=sketch([pt(o,3,2)],[scircle(c,o,2)],[fix(o,3,2),radius(c,2)],origin=(5,-2,1),u=y,v=(-1,0,0))
part disk=extrude(s,3)
instance installed=place(disk,at=(100,20,10),axis=y,angle=90)
mate lock=ground(installed)";
    let built = m.call("eval", json!({"code":src,"out":["disk.iforge"]}));
    assert_eq!(built["valid"], true, "{built}");
    let sketch = json!({"kind":"sketch","name":"s","instance":"installed"});
    let interfaces = json!({"kind":"interfaces","definition":"disk","type":"cylinder","axis":"z","mode":"compact"});
    for (q, phrase) in [
        (&sketch, "solved_world="),
        (&interfaces, "cylindrical_axis r=2"),
    ] {
        let receipt = m.rpc(
            "tools/call",
            json!({"name":"inspect","arguments":{"query":q}}),
        );
        let data = &receipt["structuredContent"];
        assert_eq!(data["revision"], 1);
        assert!(
            receipt["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(phrase),
            "{receipt}"
        );
        let cli = Command::new(EXE)
            .current_dir(dir.path())
            .args([
                "inspect",
                "disk.iforge",
                "--query",
                &q.to_string(),
                "--json",
            ])
            .output()
            .unwrap();
        assert!(cli.status.success(), "{cli:?}");
        assert_eq!(&serde_json::from_slice::<Json>(&cli.stdout).unwrap(), data);
    }
    let before = m.call("inspect", json!({"query":sketch}));
    assert_eq!(
        before["points"]["o"]["solved_world"],
        json!([101., 21., 7.])
    );
    let bad = "let f=datum((0,0,0),\nu=(1,0))\npart p=box(1,2,3)";
    let receipt = m.rpc(
        "tools/call",
        json!({"name":"eval","arguments":{"code":bad}}),
    );
    let data = &receipt["structuredContent"];
    let error = &data["error"];
    assert_eq!(error["line"], 2);
    assert_eq!(error["argument"]["actual"], "list[2]");
    assert_eq!(error["argument"]["parameter"], "u");
    assert_eq!(data["state_changed"], false);
    let text = receipt["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("datum.u") && text.contains("u=(1,0,0)"),
        "{text}"
    );
    fs::write(dir.path().join("bad.iforge"), bad).unwrap();
    let cli = Command::new(EXE)
        .current_dir(dir.path())
        .args(["eval", "bad.iforge", "--json"])
        .output()
        .unwrap();
    assert!(!cli.status.success());
    assert_eq!(
        &serde_json::from_slice::<Json>(&cli.stdout).unwrap()["error"],
        error
    );
    stop_test_worker(&m);
    assert_eq!(
        m.call("inspect", json!({"query":sketch}))["error"]["code"],
        "E_KERNEL"
    );
    assert_eq!(m.call("inspect", json!({"query":sketch})), before);
}
