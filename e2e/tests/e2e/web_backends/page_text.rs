use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use serde_json::{Value, json};

use crate::extensions::backend_support::{
    call_tools, call_tools_with_environment, enable_backend, parse_output,
};

const FILLER: &str = "Enough words to be taken for the content of the page. ";

fn read_page(html: &str, settings: &[&str]) -> Value {
    let fixture = TestFixture::new("page-text");
    fixture.suppress_official_extensions();
    let html = html.to_owned();
    let web = MockWebBackendServer::start(move |_| WebReply {
        headers: vec![("content-type", "text/html; charset=utf-8".to_owned())],
        ..WebReply::raw_json(200, html.clone())
    });
    enable_backend(&fixture, "web_fetch", settings);
    let address = format!("{}/page", web.base_url());
    let outputs = call_tools(&fixture, &[("web_fetch", json!({ "url": address }))]);
    parse_output(&outputs[0])
}

fn text_of(body: &str) -> String {
    let page = read_page(&format!("<html><body>{body}</body></html>"), &[]);
    page["text"].as_str().unwrap().to_owned()
}

#[test]
fn an_article_keeps_its_title_and_date_but_not_the_frame_of_the_site() {
    let filler = FILLER.repeat(6);
    let html = format!(
        r#"<html><head><!-- <title>Comment</title> --><title>Page &amp; title</title>
        <script type="application/ld+json">{{"text": "<article>{filler}</article>"}}</script></head>
        <body><header>Site name</header><nav><nav>Inner menu</nav>Outer menu</nav>
        <svg/><article><header><h1>Head<span>line</span></h1><time>1 May</time><ul><li><a href="/x">Other menu</a></li></ul><ul><li>In short</li></ul></header>
        <svg><title>Icon</title><svg></svg>drawing</svg><p>{filler}</p></article>
        <footer>Imprint</footer></body></html>"#
    );
    let page = read_page(&html, &[]);
    assert_eq!(page["title"], "Page & title", "{page}");
    let text = page["text"].as_str().unwrap();
    assert!(
        text.starts_with("# Headline\n\n1 May\n\n- In short"),
        "{text}"
    );
    assert!(text.ends_with(FILLER.trim()), "{text}");
    for hidden in ["Site name", "menu", "Imprint", "Icon", "drawing", "ld+json"] {
        assert!(!text.contains(hidden), "{hidden}: {text}");
    }
}

#[test]
fn every_article_of_a_list_is_read() {
    let filler = FILLER.repeat(6);
    let text = text_of(&format!(
        "<main><article><h2>First</h2>{filler}</article><article><h2>Second</h2>{filler}</article></main>"
    ));
    assert!(
        text.contains("## First") && text.contains("## Second"),
        "{text}"
    );
}

#[test]
fn tags_are_told_apart_and_words_stay_whole() {
    let text = text_of(
        r#"<link itemprop="url" href="https://example.invalid/hidden"><abbr data-href="https://example.invalid/no">HTML</abbr>
        <p><b>Go</b>lang and <code>fmt</code>.<code>Println</code>, 5 &lt; 6 &amp;lt; &euro;7 &#8364;8 &unknown;
        <a title="a > b" data-href="x" href='https://example.invalid/a?b=1&amp;c=2'>the <i>link</i></a></p>
        <ul><li><p>one</p></li><li>two</ul><ol><li> <p>first</p><li>second</ol>"#,
    );
    assert_eq!(
        text,
        "HTML\n\n**Go**lang and `fmt`.`Println`, 5 < 6 &lt; €7 €8 &unknown; [the *link*](https://example.invalid/a?b=1&c=2)\n\n- one\n\n- two\n\n1. first\n\n2. second"
    );
}

#[test]
fn code_and_tables_keep_their_shape() {
    let text = text_of(
        "<pre><code>if x:&#10;&#9;<b>go</b>()<br>    end\n\n\n```\nfence\n```</code></pre><p>a   b</p>\
         <table><tr><th>Name<th>Page<tr><td>x|y</td><td><a href=\"https://example.invalid/p\">p</a></td></tr></table><p>after</p>\
         <table><tr><td>frame<table><tr><td>1<td>2</table></td></tr></table>",
    );
    assert_eq!(
        text,
        "````\nif x:\n\tgo()\n    end\n\n\n```\nfence\n```\n````\n\na b\n\n| Name | Page |\n| --- | --- |\n| x\\|y | [p](https://example.invalid/p) |\n\nafter\n\nframe\n\n| 1 | 2 |\n| --- | --- |"
    );
}

#[test]
fn quotes_keep_their_mark_on_every_line() {
    let text = text_of(
        "<blockquote><p>one</p><p>two</p><pre>a\n  b</pre><blockquote>inner</blockquote></blockquote><p><code>a `` b</code></p>",
    );
    assert_eq!(
        text,
        "> one\n>\n> two\n>\n> ```\n> a\n>   b\n> ```\n>\n> > inner\n\n``` a `` b ```"
    );
}

#[test]
fn a_page_is_left_as_it_is_when_markdown_is_switched_off() {
    let html = "<html><title>Raw</title><body><p>text</p></body></html>";
    let page = read_page(html, &["extract_markdown=false"]);
    assert_eq!(page["text"], html, "{page}");
    assert_eq!(page["title"], "Raw", "{page}");
}

#[test]
fn a_page_read_online_respects_max_bytes() {
    let fixture = TestFixture::new("online-max-bytes");
    fixture.suppress_official_extensions();
    let long_page = format!("{}é{}", "a".repeat(5999), "b".repeat(50_000));
    let short_page = "short answer".to_owned();
    let web = MockWebBackendServer::start(move |request| match request.path.as_str() {
        "/refused-long" | "/refused-short" => {
            WebReply::raw_json(403, "<p>blocked</p>").with_header("content-type", "text/html")
        }
        "/parallel" => {
            let text = if request.body.contains("refused-long") {
                &long_page
            } else {
                &short_page
            };
            WebReply::json(
                200,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "result": {
                        "content": [{
                            "type": "text",
                            "text": json!({
                                "results": [{ "title": "Online", "excerpts": [], "full_content": text }]
                            }).to_string()
                        }]
                    }
                }),
            )
        }
        _ => WebReply::raw_json(429, r#"{"error":"busy"}"#),
    });
    let parallel = format!("parallel_url={}/parallel", web.base_url());
    let exa = format!("exa_url={}/exa", web.base_url());
    let jina = format!("jina_url={}/jina", web.base_url());
    enable_backend(
        &fixture,
        "web_fetch",
        &["max_bytes=2048", &parallel, &exa, &jina],
    );
    let proxy = web.base_url();
    let outputs = call_tools_with_environment(
        &fixture,
        &[
            (
                "web_fetch",
                json!({ "url": "http://site.example.invalid/refused-long", "max_bytes": 6000 }),
            ),
            (
                "web_fetch",
                json!({ "url": "http://site.example.invalid/refused-long" }),
            ),
            (
                "web_fetch",
                json!({ "url": "http://site.example.invalid/refused-short", "max_bytes": 6000 }),
            ),
        ],
        &[
            ("HTTP_PROXY", proxy.as_str()),
            ("http_proxy", proxy.as_str()),
            ("NO_PROXY", "127.0.0.1"),
            ("no_proxy", "127.0.0.1"),
        ],
    );

    let cut = parse_output(&outputs[0]);
    let cut_text = cut["text"].as_str().unwrap();
    let total_bytes = 5999 + "é".len() + 50_000;
    assert_eq!(cut["backend"], "Parallel", "{cut}");
    assert_eq!(cut["complete"], false, "{cut}");
    assert_eq!(cut_text.len(), 5999, "{cut}");
    assert_eq!(
        cut["note"],
        format!(
            "read through Parallel, because the site answered with HTTP 403; only the first 5999 of {total_bytes} bytes were returned"
        ),
        "{cut}"
    );

    let config_cut = parse_output(&outputs[1]);
    assert_eq!(config_cut["backend"], "Parallel", "{config_cut}");
    assert_eq!(config_cut["complete"], false, "{config_cut}");
    assert_eq!(
        config_cut["text"].as_str().unwrap().len(),
        2048,
        "{config_cut}"
    );
    assert_eq!(
        config_cut["note"],
        format!(
            "read through Parallel, because the site answered with HTTP 403; only the first 2048 of {total_bytes} bytes were returned"
        ),
        "{config_cut}"
    );

    let whole = parse_output(&outputs[2]);
    assert_eq!(whole["backend"], "Parallel", "{whole}");
    assert_eq!(whole["complete"], true, "{whole}");
    assert_eq!(whole["text"], "short answer", "{whole}");
    assert_eq!(
        whole["note"], "read through Parallel, because the site answered with HTTP 403",
        "{whole}"
    );
}
