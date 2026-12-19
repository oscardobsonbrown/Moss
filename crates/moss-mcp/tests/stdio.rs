use moss_mcp::{Request, Response};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

struct McpClient {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl McpClient {
    fn spawn(root: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_moss-mcp"))
            .env("MOSS_DATA_DIR", root)
            .env("MOSS_AGENT_NAME", "Test Agent")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut client = Self {
            child,
            input,
            output,
        };
        let init = client.exchange(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }
        }));
        assert_eq!(init["id"], 1);
        assert!(init.get("result").is_some(), "{init}");
        writeln!(
            client.input,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        client.input.flush().unwrap();
        client
    }

    fn send(&mut self, value: &Value) {
        writeln!(self.input, "{value}").unwrap();
        self.input.flush().unwrap();
    }

    fn recv(&mut self) -> Value {
        let mut line = String::new();
        let n = self.output.read_line(&mut line).unwrap();
        assert!(n > 0, "moss-mcp closed stdout unexpectedly");
        serde_json::from_str(&line).unwrap()
    }

    fn exchange(&mut self, value: Value) -> Value {
        self.send(&value);
        self.recv()
    }

    fn send_batch_and_collect(&mut self, requests: &[Value]) -> HashMap<i64, Value> {
        for req in requests {
            writeln!(self.input, "{req}").unwrap();
        }
        self.input.flush().unwrap();
        let mut responses = HashMap::new();
        for _ in 0..requests.len() {
            let msg = self.recv();
            let id = msg["id"].as_i64().unwrap();
            responses.insert(id, msg);
        }
        responses
    }

    fn close(mut self) {
        drop(self.input);
        let _ = self.child.wait();
    }
}

fn tool_result_text(response: &Value) -> &str {
    response["result"]["content"][0]["text"].as_str().unwrap()
}

fn is_tool_error(response: &Value) -> bool {
    response["result"]["isError"].as_bool().unwrap_or(false)
}

#[test]
fn stdio_mcp_client_routes_to_local_socket() {
    let root = PathBuf::from("/tmp").join(format!("mcp-test-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "test-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();
    let backend = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        let request: Request = serde_json::from_str(&line).unwrap();
        assert_eq!(request.token, "test-secret");
        assert_eq!(request.actor_name, "Test Agent");
        assert_eq!(request.method, "read_page");
        assert_eq!(request.workspace_id, "workspace");
        assert_eq!(request.args["page_id"], "page");
        writeln!(
            stream,
            "{}",
            serde_json::to_string(&Response::ok(json!({"page":"hello"}))).unwrap()
        )
        .unwrap();
    });
    let mut client = McpClient::spawn(&root);
    let list = client.exchange(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    for name in [
        "read_page",
        "create_page",
        "rename_page",
        "list_trash",
        "trash_page",
        "restore_page",
    ] {
        assert!(
            list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == name)
        );
    }
    let result = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "read_page",
            "arguments": {"workspace_id": "workspace", "page_id": "page"}
        }
    }));
    assert_eq!(result["id"], 3);
    assert!(result.to_string().contains("hello"));
    assert!(!result.to_string().contains("test-secret"));
    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn parallel_tool_calls_succeed_without_corrupting_socket() {
    let root = PathBuf::from("/tmp").join(format!("mcp-par-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "parallel-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();
    let handled = Arc::new(AtomicUsize::new(0));
    let handled_server = handled.clone();
    let backend = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            let request: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(request.token, "parallel-secret");
            let count = handled_server.fetch_add(1, Ordering::SeqCst) + 1;
            let reply = match request.method.as_str() {
                "list_workspaces" => Response::ok(json!({"workspaces":[{"id":"ws-1"}]})),
                "find_pages" => {
                    thread::sleep(Duration::from_millis(5));
                    Response::ok(json!({
                        "query": request.args["query"],
                        "seq": count
                    }))
                }
                other => Response::error(format!("unexpected method {other}")),
            };
            writeln!(stream, "{}", serde_json::to_string(&reply).unwrap()).unwrap();
            line.clear();
        }
    });

    let mut client = McpClient::spawn(&root);
    let initial_ws = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&initial_ws), "{initial_ws}");

    let initial_find = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": "find_pages", "arguments": {"workspace_id": "ws-1", "query": "warmup"}}
    }));
    assert!(!is_tool_error(&initial_find), "{initial_find}");

    // Send 6 concurrent find_pages requests in a single burst before reading any replies.
    let batch: Vec<Value> = (0..6)
        .map(|i| {
            json!({
                "jsonrpc": "2.0",
                "id": 10 + i,
                "method": "tools/call",
                "params": {
                    "name": "find_pages",
                    "arguments": {"workspace_id": "ws-1", "query": format!("topic-{i}")}
                }
            })
        })
        .collect();
    let responses = client.send_batch_and_collect(&batch);
    for i in 0..6 {
        let resp = &responses[&(10 + i)];
        assert!(!is_tool_error(resp), "request {i} failed: {resp}");
        let payload: Value = serde_json::from_str(tool_result_text(resp)).unwrap();
        assert_eq!(payload["query"], format!("topic-{i}"));
    }

    let final_ws = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&final_ws), "{final_ws}");
    assert_eq!(handled.load(Ordering::SeqCst), 9);

    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovers_after_server_drops_connection_and_handles_parallel_calls() {
    let root = PathBuf::from("/tmp").join(format!("mcp-drop-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "drop-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();
    let (dropped_tx, dropped_rx) = mpsc::channel();
    let backend = thread::spawn(move || {
        // Connection 1: handle two initial calls, then close the socket (simulating idle drop).
        {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            for _ in 0..2 {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let request: Request = serde_json::from_str(&line).unwrap();
                assert_eq!(request.token, "drop-secret");
                let reply = Response::ok(json!({"method": request.method, "conn": 1}));
                writeln!(stream, "{}", serde_json::to_string(&reply).unwrap()).unwrap();
            }
        }
        dropped_tx.send(()).unwrap();

        // Connection 2: accept reconnect and serve 4 parallel find_pages + 1 list_workspaces.
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            let request: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(request.token, "drop-secret");
            let reply = Response::ok(json!({
                "method": request.method,
                "query": request.args["query"],
                "conn": 2
            }));
            writeln!(stream, "{}", serde_json::to_string(&reply).unwrap()).unwrap();
            line.clear();
        }
    });

    let mut client = McpClient::spawn(&root);
    let r1 = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&r1), "{r1}");
    let r2 = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": "find_pages", "arguments": {"workspace_id": "ws-1", "query": "first"}}
    }));
    assert!(!is_tool_error(&r2), "{r2}");

    // Wait until server has closed connection 1.
    dropped_rx.recv_timeout(Duration::from_secs(2)).unwrap();

    // Send 4 parallel find_pages calls concurrently after the peer dropped connection 1.
    let batch: Vec<Value> = (0..4)
        .map(|i| {
            json!({
                "jsonrpc": "2.0",
                "id": 20 + i,
                "method": "tools/call",
                "params": {
                    "name": "find_pages",
                    "arguments": {"workspace_id": "ws-1", "query": format!("after-drop-{i}")}
                }
            })
        })
        .collect();
    let responses = client.send_batch_and_collect(&batch);
    for i in 0..4 {
        let resp = &responses[&(20 + i)];
        assert!(!is_tool_error(resp), "parallel call {i} failed: {resp}");
        let payload: Value = serde_json::from_str(tool_result_text(resp)).unwrap();
        assert_eq!(payload["query"], format!("after-drop-{i}"));
        assert_eq!(payload["conn"], 2);
    }

    let after = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 30,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&after), "{after}");

    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovers_after_socket_restart_and_token_rotation() {
    let root = PathBuf::from("/tmp").join(format!("mcp-rst-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "secret-v1").unwrap();
    let socket_path = root.join("mcp/service.sock");

    // Server instance 1
    let listener1 = UnixListener::bind(&socket_path).unwrap();
    let server1 = thread::spawn(move || {
        let (mut stream, _) = listener1.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let request: Request = serde_json::from_str(&line).unwrap();
        assert_eq!(request.token, "secret-v1");
        writeln!(
            stream,
            "{}",
            serde_json::to_string(&Response::ok(json!({"generation": 1}))).unwrap()
        )
        .unwrap();
    });

    let mut client = McpClient::spawn(&root);
    let gen1 = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&gen1), "{gen1}");
    assert!(tool_result_text(&gen1).contains("\"generation\":1"));

    // Stop server 1 and remove service.sock (simulating Moss quit or MCP toggle off).
    server1.join().unwrap();
    fs::remove_file(&socket_path).unwrap();

    let while_down = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(is_tool_error(&while_down), "{while_down}");

    // Start server instance 2 with a fresh socket and rotated token.
    fs::write(root.join("mcp/token"), "secret-v2").unwrap();
    let listener2 = UnixListener::bind(&socket_path).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_server = stop.clone();
    let server2 = thread::spawn(move || {
        let (mut stream, _) = listener2.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while !stop_server.load(Ordering::Acquire) && reader.read_line(&mut line).unwrap() > 0 {
            let request: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(request.token, "secret-v2");
            let reply = Response::ok(json!({
                "generation": 2,
                "method": request.method,
                "query": request.args["query"]
            }));
            writeln!(stream, "{}", serde_json::to_string(&reply).unwrap()).unwrap();
            line.clear();
        }
    });

    let gen2 = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&gen2), "{gen2}");
    assert!(tool_result_text(&gen2).contains("\"generation\":2"));

    let batch: Vec<Value> = (0..4)
        .map(|i| {
            json!({
                "jsonrpc": "2.0",
                "id": 40 + i,
                "method": "tools/call",
                "params": {
                    "name": "find_pages",
                    "arguments": {"workspace_id": "ws-1", "query": format!("restarted-{i}")}
                }
            })
        })
        .collect();
    let responses = client.send_batch_and_collect(&batch);
    for i in 0..4 {
        let resp = &responses[&(40 + i)];
        assert!(!is_tool_error(resp), "{resp}");
        let payload: Value = serde_json::from_str(tool_result_text(resp)).unwrap();
        assert_eq!(payload["generation"], 2);
        assert_eq!(payload["query"], format!("restarted-{i}"));
    }

    stop.store(true, Ordering::Release);
    client.close();
    server2.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovers_from_mid_request_eof_for_reads_and_unwedges_for_mutations() {
    let root = PathBuf::from("/tmp").join(format!("mcp-eof-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "eof-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();

    let create_attempts = Arc::new(AtomicUsize::new(0));
    let create_attempts_server = create_attempts.clone();
    let backend = thread::spawn(move || {
        // Connection 1: answer list_workspaces, then read find_pages and drop without replying (EOF).
        {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            writeln!(
                stream,
                "{}",
                serde_json::to_string(&Response::ok(json!({"step": 1}))).unwrap()
            )
            .unwrap();
            line.clear();
            reader.read_line(&mut line).unwrap();
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req.method, "find_pages");
        }

        // Connection 2: answer retried find_pages, then read create_page and drop without replying (EOF).
        {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req.method, "find_pages");
            writeln!(
                stream,
                "{}",
                serde_json::to_string(&Response::ok(json!({"retried": true}))).unwrap()
            )
            .unwrap();
            line.clear();
            reader.read_line(&mut line).unwrap();
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req.method, "create_page");
            create_attempts_server.fetch_add(1, Ordering::SeqCst);
        }

        // Connection 3: verify the subsequent call reconnects cleanly and does not stay wedged.
        {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req.method, "list_workspaces");
            writeln!(
                stream,
                "{}",
                serde_json::to_string(&Response::ok(json!({"recovered": true}))).unwrap()
            )
            .unwrap();
        }
    });

    let mut client = McpClient::spawn(&root);
    let init_ws = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&init_ws), "{init_ws}");

    // Read-only find_pages transparently reconnects and succeeds on mid-request EOF.
    let find = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": "find_pages", "arguments": {"workspace_id": "ws-1", "query": "retry"}}
    }));
    assert!(!is_tool_error(&find), "{find}");
    assert!(tool_result_text(&find).contains("\"retried\":true"));

    // Mutating create_page does NOT replay after mid-request EOF, returning unknown outcome error.
    let create = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {"name": "create_page", "arguments": {"workspace_id": "ws-1", "title": "Once"}}
    }));
    assert!(is_tool_error(&create), "{create}");
    assert!(tool_result_text(&create).contains("outcome is unknown"));
    assert_eq!(create_attempts.load(Ordering::SeqCst), 1);

    // Subsequent call recovers cleanly on a fresh connection.
    let recovered = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&recovered), "{recovered}");
    assert!(tool_result_text(&recovered).contains("\"recovered\":true"));

    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn starts_without_socket_and_connects_when_service_appears() {
    let root = PathBuf::from("/tmp").join(format!("mcp-lazy-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&root).unwrap();

    let mut client = McpClient::spawn(&root);
    let before = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(is_tool_error(&before), "{before}");

    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "lazy-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();
    let backend = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let req: Request = serde_json::from_str(&line).unwrap();
        assert_eq!(req.token, "lazy-secret");
        writeln!(
            stream,
            "{}",
            serde_json::to_string(&Response::ok(json!({"ready": true}))).unwrap()
        )
        .unwrap();
    });

    let after = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&after), "{after}");
    assert!(tool_result_text(&after).contains("\"ready\":true"));

    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stdio_exposes_and_routes_database_record_and_block_tools() {
    let root = PathBuf::from("/tmp").join(format!("mcp-db-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "db-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();

    let backend = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req.token, "db-secret");
            assert_eq!(req.workspace_id, "ws-1");
            let reply = Response::ok(json!({
                "method": req.method,
                "args": req.args,
            }));
            writeln!(stream, "{}", serde_json::to_string(&reply).unwrap()).unwrap();
            line.clear();
        }
    });

    let mut client = McpClient::spawn(&root);
    let list = client.exchange(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    let tools = list["result"]["tools"].as_array().unwrap();
    for name in [
        "list_workspaces",
        "create_page",
        "create_database",
        "add_property",
        "add_property_option",
        "create_record",
        "move_page",
        "append_blocks",
        "upload_image",
        "rename_page",
        "list_trash",
        "trash_page",
        "restore_page",
        "find_pages",
        "read_page",
        "edit_block",
        "edit_cell",
        "list_comments",
        "create_comment",
        "reply_comment",
        "resolve_comment",
        "page_history",
        "status",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == name),
            "missing tool {name}"
        );
    }

    let cases = [
        (
            10,
            "create_database",
            json!({
                "workspace_id": "ws-1",
                "parent_id": "parent-1",
                "title": "Weekly Meal Plans",
                "properties": [
                    {"name": "Date", "kind": "date"},
                    {"name": "Recipes", "kind": "multi_select", "options": ["Pasta", "Salad"]}
                ]
            }),
        ),
        (
            11,
            "add_property",
            json!({
                "workspace_id": "ws-1",
                "page_id": "db-1",
                "name": "Calories",
                "kind": "number"
            }),
        ),
        (
            12,
            "add_property_option",
            json!({
                "workspace_id": "ws-1",
                "page_id": "db-1",
                "property_id": "prop-recipes",
                "name": "Salmon Bowl",
                "color": "blue"
            }),
        ),
        (
            13,
            "create_record",
            json!({
                "workspace_id": "ws-1",
                "page_id": "db-1",
                "title": "Week 1",
                "values": {
                    "prop-date": "2026-12-14",
                    "prop-recipes": ["Pasta", "Salmon Bowl"]
                }
            }),
        ),
        (
            14,
            "move_page",
            json!({
                "workspace_id": "ws-1",
                "page_id": "db-1",
                "expected_parent_id": "parent-1",
                "parent_id": null
            }),
        ),
        (
            15,
            "append_blocks",
            json!({
                "workspace_id": "ws-1",
                "page_id": "rec-page-1",
                "blocks": [
                    {"kind": "heading2", "text": "Ingredients"},
                    {"kind": "bulleted_list", "text": "Salmon"},
                    {"kind": "image", "file_path": "/tmp/meal.jpg", "caption": "Plated salmon"}
                ]
            }),
        ),
        (
            16,
            "upload_image",
            json!({
                "workspace_id": "ws-1",
                "page_id": "rec-page-1",
                "file_path": "/tmp/lunch.webp",
                "caption": "Lunch photo",
                "after_block_id": "blk-1",
                "expected_blocks": []
            }),
        ),
        (
            17,
            "read_page",
            json!({
                "workspace_id": "ws-1",
                "page_id": "db-1",
                "limit": 25,
                "offset": 5
            }),
        ),
    ];

    for (id, name, arguments) in cases {
        let resp = client.exchange(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments}
        }));
        assert!(!is_tool_error(&resp), "{name} failed: {resp}");
        let payload: Value = serde_json::from_str(tool_result_text(&resp)).unwrap();
        assert_eq!(payload["method"], name);
        if name == "read_page" {
            assert_eq!(payload["args"]["limit"], 25);
            assert_eq!(payload["args"]["offset"], 5);
        }
        if name == "upload_image" {
            assert_eq!(payload["args"]["file_path"], "/tmp/lunch.webp");
            assert_eq!(payload["args"]["caption"], "Lunch photo");
            assert_eq!(payload["args"]["after_block_id"], "blk-1");
            assert_eq!(payload["args"]["expected_blocks"], json!([]));
        }
        if name == "append_blocks" {
            assert_eq!(payload["args"]["blocks"][2]["kind"], "image");
            assert_eq!(payload["args"]["blocks"][2]["file_path"], "/tmp/meal.jpg");
            assert_eq!(payload["args"]["blocks"][2]["caption"], "Plated salmon");
        }
    }

    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn new_mutating_tools_are_not_replayed_after_mid_request_eof() {
    let root = PathBuf::from("/tmp").join(format!("mcp-mut-eof-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "mut-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();

    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_server = attempts.clone();
    let backend = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        writeln!(
            stream,
            "{}",
            serde_json::to_string(&Response::ok(json!({"workspaces": []}))).unwrap()
        )
        .unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        let req: Request = serde_json::from_str(&line).unwrap();
        assert_eq!(req.method, "create_record");
        attempts_server.fetch_add(1, Ordering::SeqCst);
    });

    let mut client = McpClient::spawn(&root);
    let ws = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&ws), "{ws}");

    let rec = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "create_record",
            "arguments": {"workspace_id": "ws-1", "page_id": "db-1", "title": "Once"}
        }
    }));
    assert!(is_tool_error(&rec), "{rec}");
    assert!(tool_result_text(&rec).contains("outcome is unknown"));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn upload_image_schema_and_non_replay_on_mid_request_eof() {
    let root = PathBuf::from("/tmp").join(format!("mcp-img-eof-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(root.join("mcp")).unwrap();
    fs::write(root.join("mcp/token"), "img-secret").unwrap();
    let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();

    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_server = attempts.clone();
    let backend = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        writeln!(
            stream,
            "{}",
            serde_json::to_string(&Response::ok(json!({"workspaces": []}))).unwrap()
        )
        .unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        let req: Request = serde_json::from_str(&line).unwrap();
        assert_eq!(req.method, "upload_image");
        assert_eq!(req.args["file_path"], "/tmp/photo.png");
        attempts_server.fetch_add(1, Ordering::SeqCst);
    });

    let mut client = McpClient::spawn(&root);
    let list = client.exchange(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let upload_tool = tools
        .iter()
        .find(|t| t["name"] == "upload_image")
        .expect("upload_image tool must be listed");
    let props = upload_tool["inputSchema"]["properties"]
        .as_object()
        .unwrap();
    for key in [
        "workspace_id",
        "page_id",
        "file_path",
        "caption",
        "after_block_id",
        "expected_blocks",
    ] {
        assert!(props.contains_key(key), "missing upload_image prop {key}");
    }
    let append_tool = tools
        .iter()
        .find(|t| t["name"] == "append_blocks")
        .expect("append_blocks tool must be listed");
    let append_schema = append_tool["inputSchema"].to_string();
    assert!(append_schema.contains("file_path"), "{append_schema}");
    assert!(append_schema.contains("caption"), "{append_schema}");

    let ws = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": "list_workspaces", "arguments": {}}
    }));
    assert!(!is_tool_error(&ws), "{ws}");

    let upload = client.exchange(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "upload_image",
            "arguments": {
                "workspace_id": "ws-1",
                "page_id": "page-1",
                "file_path": "/tmp/photo.png",
                "caption": "Meal"
            }
        }
    }));
    assert!(is_tool_error(&upload), "{upload}");
    assert!(tool_result_text(&upload).contains("outcome is unknown"));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    client.close();
    backend.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}
