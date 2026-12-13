use anyhow::Result;
use pica::{Capabilities, Source, Store, plugins};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

fn server(responses: Vec<&'static str>) -> Result<(String, thread::JoinHandle<Vec<String>>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}/prefix", listener.local_addr()?);
    let task = thread::spawn(move || {
        responses.into_iter().map(|response| {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let headers = reader.by_ref().lines().map(Result::unwrap).take_while(|line| !line.is_empty()).collect::<Vec<_>>().join("\n").to_ascii_lowercase();
            let length = headers.lines().find_map(|line| line.strip_prefix("content-length: ")).unwrap_or("0").parse().unwrap();
            let mut bytes = vec![0;length];
            reader.read_exact(&mut bytes).unwrap();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
            format!("{headers}\n{}",String::from_utf8(bytes).unwrap())
        }).collect()
    });
    Ok((address, task))
}

#[test]
fn aimux_routes_real_generation_only_on_request() -> Result<()> {
    let (address, task) = server(vec![
        r#"{"id":"resp_1","object":"response","created_at":1,"model":"demo","status":"completed","output":[{"type":"message","id":"msg_1","status":"completed","role":"assistant","content":[{"type":"output_text","text":"OK","annotations":[]}]}],"usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4}}"#,
        r#"{"id":"chatcmpl-1","model":"demo","created":1,"choices":[{"index":0,"message":{"role":"assistant","content":"OK"},"finish_reason":"stop"}]}"#,
        r#"{"id":"msg_1","model":"demo","type":"message","role":"assistant","content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":3,"output_tokens":1}}"#,
        r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"OK"}]},"finishReason":"STOP"}]}"#,
    ])?;
    let mut provider = Source::new(plugins::pages()?[0], &address, "test-key".into(), "")?;
    provider.models.insert("demo".into(), "vendor".into());
    assert!(provider.test_model("missing", "openai").is_err());
    for protocol in ["openai", "chat", "anthropic", "gemini"] {
        let report = provider.test_model("demo", protocol)?;
        assert!(!report.contains("test-key"));
    }
    let requests = task.join().unwrap();
    for (request, path) in requests.iter().zip([
        "v1/responses",
        "v1/chat/completions",
        "v1/messages",
        "v1beta/models/demo:generatecontent",
    ]) {
        assert!(request.starts_with(&format!("post /prefix/{path}")));
        assert!(request.contains("Reply with OK.") && request.contains("32"));
    }
    assert!(requests[0].contains("authorization: bearer test-key"));
    assert!(requests[2].contains("x-api-key: test-key"));
    assert!(requests[3].contains("x-goog-api-key: test-key"));
    Ok(())
}

#[test]
fn sync_refreshes_catalogs_without_overwriting_manual_models() -> Result<()> {
    let (address, task) = server(vec![
        r#"{"data":[{"id":"old"}]}"#,
        r#"{"data":[{"id":"new"}]}"#,
        r#"{"data":[{"id":"remote"}]}"#,
        r#"{"servers":[{"name":"tools","path":"/mcp/tools"}]}"#,
    ])?;
    let pages = plugins::pages()?;
    let endpoint = format!("{address}/v1");
    let mut store = Store::default();
    let custom = Source::new(pages[1], &endpoint, "test".into(), "")?;
    assert!(custom.can_sync() && !custom.sync_enabled());
    store.sources.insert("custom".into(), custom);
    let mut magpie = Source::new(pages[0], &address, "test".into(), "")?;
    magpie.capabilities = Some(Capabilities::default());
    magpie.skip_mcp = true;
    magpie.skip_library = true;
    assert!(magpie.can_sync() && !magpie.sync_enabled());
    store.sources.insert("magpie".into(), magpie);
    let mut manual = Source::new(pages[1], &endpoint, "test".into(), "pinned")?;
    assert!(!manual.can_sync());
    manual.capabilities = Some(Capabilities {
        mcp: true,
        library: false,
    });
    manual.skip_library = true;
    store.sources.insert("manual".into(), manual);
    store.sync()?;
    let requests = task.join().unwrap();
    assert!(
        requests[..3]
            .iter()
            .all(|request| request.starts_with("get /prefix/v1/models "))
    );
    assert!(requests[3].starts_with("get /prefix/v1/magpie/mcp "));
    assert!(store.sources["custom"].models.contains_key("new"));
    assert!(!store.sources["custom"].models.contains_key("old"));
    assert!(store.sources["magpie"].models.contains_key("remote"));
    assert!(store.sources["manual"].models.contains_key("pinned"));
    assert!(store.sources["manual"].mcp.contains_key("tools"));
    let cached = serde_json::to_value(&store)?;
    assert!(store.sync().is_err());
    assert_eq!(serde_json::to_value(&store)?, cached);
    Ok(())
}

#[test]
fn discovery_preserves_prefix_auth_and_pagination() -> Result<()> {
    let (address, task) = server(vec![
        r#"{"data":[{"id":"a"}]}"#,
        r#"{"data":[{"id":"b","display_name":"Beta"}]}"#,
        r#"{"models":[{"name":"models/embed","supportedGenerationMethods":["embedContent"]}],"nextPageToken":"tok"}"#,
        r#"{"models":[{"name":"models/c","displayName":"Gamma"}]}"#,
    ])?;
    let pages = plugins::pages()?;
    for (kind, suffix, id) in [
        ("openai", "/v1", "a"),
        ("anthropic", "", "b"),
        ("gemini", "/v1beta", "c"),
    ] {
        let page = pages.iter().find(|page| page.id == kind).unwrap();
        let provider = Source::new(*page, &format!("{address}{suffix}"), "test-key".into(), "")?;
        assert_eq!(provider.models.len(), 1);
        assert!(provider.models.contains_key(id));
        if kind == "gemini" {
            assert_eq!(provider.labels[id], "Gamma");
        }
    }
    let requests = task.join().unwrap();
    assert!(requests[0].starts_with("get /prefix/v1/models "));
    assert!(requests[1].contains("x-api-key: test-key"));
    assert!(requests[3].starts_with("get /prefix/v1beta/models?pagetoken=tok "));
    Ok(())
}

#[test]
fn resources_are_independent_of_inference_protocol() -> Result<()> {
    let library = r#"{"skills":[],"texts":{"main":"Hello"}}"#;
    let mcp = r#"{"servers":[{"name":"tools","path":"/mcp/tools"}]}"#;
    let unsupported = r#"{"data":[]}"#;
    let (address, task) = server(vec![
        unsupported,
        unsupported,
        mcp,
        unsupported,
        unsupported,
        library,
        mcp,
        library,
        mcp,
        library,
        mcp,
        library,
    ])?;
    let page = plugins::pages()?[1];
    let url = format!("{address}/v1");
    let mut store = Store::default();
    let probe = || page.probe(&store, "custom", &url, "test-key".into());
    assert!(probe().is_err());
    assert_eq!(
        probe()?,
        Capabilities {
            mcp: true,
            library: false
        }
    );
    assert_eq!(
        probe()?,
        Capabilities {
            mcp: false,
            library: true
        }
    );
    let caps = probe()?;
    page.save(
        &mut store,
        plugins::Connection {
            name: "custom".into(),
            address: url,
            key: "test-key".into(),
            model: "manual".into(),
            capabilities: Some(caps),
            ..Default::default()
        },
        false,
    )?;
    store.sync()?;
    let source = &store.sources["custom"];
    assert_eq!(source.kind, "openai");
    assert!(source.models.contains_key("manual"));
    assert_eq!(source.prompts["main"], "Hello");
    assert_eq!(source.mcp["tools"], format!("{address}/mcp/tools"));
    assert!(
        task.join()
            .unwrap()
            .iter()
            .all(|request| request.starts_with("get /prefix/v1/magpie/"))
    );
    Ok(())
}
