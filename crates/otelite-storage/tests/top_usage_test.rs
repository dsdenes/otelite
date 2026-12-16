use otelite_core::api::AgentTokenUsage;
use otelite_core::filters::GenAiFilters;
use otelite_storage::sqlite::{reader, schema};
use rusqlite::Connection;

fn setup_test_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    schema::initialize_schema(&conn).unwrap();
    conn
}

struct TestSpan<'a> {
    span_id: &'a str,
    session_id: &'a str,
    conversation_id: &'a str,
    model: &'a str,
    start: i64,
    tokens: (u64, u64, u64, u64, u64),
}

fn insert_span(conn: &Connection, span: TestSpan) {
    let TestSpan {
        span_id,
        session_id,
        conversation_id,
        model,
        start,
        tokens,
    } = span;
    let (input, output, cache_creation, cache_read, reasoning) = tokens;
    let attributes = format!(
        r#"{{"gen_ai.system":"anthropic","session.id":"{session_id}","gen_ai.conversation.id":"{conversation_id}","gen_ai.request.model":"{model}","gen_ai.usage.input_tokens":"{input}","gen_ai.usage.output_tokens":"{output}","gen_ai.usage.cache_creation_input_tokens":"{cache_creation}","gen_ai.usage.cache_read_input_tokens":"{cache_read}","gen_ai.usage.reasoning_tokens":"{reasoning}"}}"#
    );
    conn.execute(
        "INSERT INTO spans (trace_id, span_id, name, kind, start_time, end_time, attributes, status_code) \
         VALUES ('t', ?1, 'llm.call', 0, ?2, ?2 + 1, ?3, 1)",
        rusqlite::params![span_id, start, attributes],
    )
    .unwrap();
}

fn usage(
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    reasoning: u64,
) -> AgentTokenUsage {
    AgentTokenUsage {
        input,
        output,
        cache_read,
        cache_write,
        reasoning,
    }
}

#[test]
fn test_top_usage_groups_models_and_tokens() {
    let conn = setup_test_db();
    insert_span(
        &conn,
        TestSpan {
            span_id: "span-1",
            session_id: "s1",
            conversation_id: "c1",
            model: "claude-sonnet-5",
            start: 1_000,
            tokens: (100, 50, 10, 5, 25),
        },
    );
    insert_span(
        &conn,
        TestSpan {
            span_id: "span-2",
            session_id: "s1",
            conversation_id: "c1",
            model: "claude-sonnet-5",
            start: 2_000,
            tokens: (20, 5, 0, 0, 0),
        },
    );
    insert_span(
        &conn,
        TestSpan {
            span_id: "span-3",
            session_id: "s2",
            conversation_id: "c2",
            model: "model-a",
            start: 3_000,
            tokens: (10, 5, 2, 1, 3),
        },
    );
    insert_span(
        &conn,
        TestSpan {
            span_id: "span-4",
            session_id: "s2",
            conversation_id: "c2",
            model: "model-b",
            start: 4_000,
            tokens: (20, 10, 4, 8, 6),
        },
    );

    let sessions =
        reader::query_top_sessions(&conn, None, None, &GenAiFilters::default(), 10).unwrap();
    assert_eq!(sessions.len(), 2);

    let s1 = &sessions[0];
    assert_eq!(s1.session_id, "s1");
    assert_eq!(s1.request_count, 2);
    assert_eq!(s1.input_tokens, 120);
    assert_eq!(s1.output_tokens, 55);
    assert_eq!(s1.total_tokens, 190);
    assert_eq!(s1.models.len(), 1);
    assert_eq!(s1.models[0].0, "claude-sonnet-5");
    assert_eq!(s1.models[0].1, usage(120, 55, 5, 10, 25));

    let s2 = &sessions[1];
    assert_eq!(s2.session_id, "s2");
    assert_eq!(s2.request_count, 2);
    assert_eq!(s2.total_tokens, 60);
    assert_eq!(s2.models.len(), 2);
    assert_eq!(s2.models[0].0, "model-a");
    assert_eq!(s2.models[0].1, usage(10, 5, 1, 2, 3));
    assert_eq!(s2.models[1].0, "model-b");
    assert_eq!(s2.models[1].1, usage(20, 10, 8, 4, 6));

    let limited =
        reader::query_top_sessions(&conn, None, None, &GenAiFilters::default(), 1).unwrap();
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].session_id, "s1");

    let conversations =
        reader::query_top_conversations(&conn, None, None, &GenAiFilters::default(), 10).unwrap();
    assert_eq!(conversations.len(), 2);

    let c1 = &conversations[0];
    assert_eq!(c1.conversation_id, "c1");
    assert_eq!(c1.request_count, 2);
    assert_eq!(c1.total_tokens, 190);
    assert_eq!(c1.models.len(), 1);
    assert_eq!(c1.models[0].0, "claude-sonnet-5");
    assert_eq!(c1.models[0].1, usage(120, 55, 5, 10, 25));

    let c2 = &conversations[1];
    assert_eq!(c2.conversation_id, "c2");
    assert_eq!(c2.request_count, 2);
    assert_eq!(c2.total_tokens, 60);
    assert_eq!(c2.models.len(), 2);
    assert_eq!(c2.models[0].1, usage(10, 5, 1, 2, 3));
    assert_eq!(c2.models[1].1, usage(20, 10, 8, 4, 6));
}
