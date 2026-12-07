#![forbid(unsafe_code)]

//! SQLite durable storage adapter (`STRICT` tables, `FTS5`, WAL mode, recursive CTE lineage)
//! implementing [`glyphgen_ports::GraphStore`].

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;

use glyphgen_kernel::graph::{
    CareerGraph, EdgeId, EdgeKind, GraphEdge, GraphNode, NodeId, NodePayload, NodeStatus,
    PrivacyTier,
};
use glyphgen_ports::{GraphStore, PortError};
use rusqlite::{Connection, OptionalExtension, params};

/// SQLite-backed durable [`CareerGraph`] store.
pub struct SqliteGraphStore {
    conn: Mutex<Connection>,
}

impl SqliteGraphStore {
    /// Opens (or creates) a SQLite database at `path` with WAL mode and foreign keys enabled.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, PortError> {
        let conn = Connection::open(path).map_err(|e| PortError::Storage(e.to_string()))?;
        Self::configure(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Opens an isolated in-memory SQLite database for deterministic offline testing.
    pub fn open_in_memory() -> Result<Self, PortError> {
        let conn = Connection::open_in_memory().map_err(|e| PortError::Storage(e.to_string()))?;
        Self::configure(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn configure(conn: &Connection) -> Result<(), PortError> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;",
        )
        .map_err(|e| PortError::Storage(e.to_string()))
    }

    /// Reads an individual node by ID (helper for tests/CLI).
    pub fn get_node(&self, node_id: &str) -> Result<Option<GraphNode>, PortError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| PortError::Storage(format!("mutex poisoned: {e}")))?;
        let mut stmt = conn
            .prepare(
                "SELECT id, status, privacy, title, body, payload_json
                 FROM nodes WHERE id = ?1",
            )
            .map_err(|e| PortError::Storage(e.to_string()))?;
        stmt.query_row(params![node_id], |row| {
            let id: String = row.get(0)?;
            let status_s: String = row.get(1)?;
            let privacy_s: String = row.get(2)?;
            let title: String = row.get(3)?;
            let body: String = row.get(4)?;
            let payload_json: String = row.get(5)?;
            Ok((id, status_s, privacy_s, title, body, payload_json))
        })
        .optional()
        .map_err(|e| PortError::Storage(e.to_string()))?
        .map(|row| decode_node_row(&row.0, &row.1, &row.2, row.3, row.4, &row.5))
        .transpose()
    }
}

fn decode_node_row(
    id: &str,
    status_s: &str,
    privacy_s: &str,
    title: String,
    body: String,
    payload_json: &str,
) -> Result<GraphNode, PortError> {
    let status = NodeStatus::parse(status_s)?;
    let privacy = PrivacyTier::parse(privacy_s)?;
    let payload: NodePayload = serde_json::from_str(payload_json)
        .map_err(|e| PortError::Storage(format!("corrupt payload_json for {id}: {e}")))?;
    Ok(GraphNode {
        id: NodeId(id.to_owned()),
        status,
        privacy,
        title,
        body,
        payload,
    })
}

impl GraphStore for SqliteGraphStore {
    fn init_schema(&self) -> Result<(), PortError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| PortError::Storage(format!("mutex poisoned: {e}")))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS nodes (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                status TEXT NOT NULL,
                privacy TEXT NOT NULL,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                payload_json TEXT NOT NULL
            ) STRICT;

            CREATE TABLE IF NOT EXISTS edges (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                from_id TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
                to_id TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
                rank INTEGER NOT NULL,
                note TEXT
            ) STRICT;

            CREATE INDEX IF NOT EXISTS idx_edges_from ON edges(from_id, kind);
            CREATE INDEX IF NOT EXISTS idx_edges_to ON edges(to_id, kind);

            CREATE TABLE IF NOT EXISTS mutations_log (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                audit_note TEXT NOT NULL,
                node_count INTEGER NOT NULL,
                edge_count INTEGER NOT NULL
            ) STRICT;

            CREATE VIRTUAL TABLE IF NOT EXISTS nodes_fts USING fts5(
                id UNINDEXED,
                title,
                body
            );",
        )
        .map_err(|e| PortError::Storage(e.to_string()))
    }

    fn load_graph(&self) -> Result<CareerGraph, PortError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| PortError::Storage(format!("mutex poisoned: {e}")))?;
        let mut graph = CareerGraph::new();

        {
            let mut stmt = conn
                .prepare(
                    "SELECT id, status, privacy, title, body, payload_json
                     FROM nodes ORDER BY id ASC",
                )
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                })
                .map_err(|e| PortError::Storage(e.to_string()))?;

            for row in rows {
                let (id, status_s, privacy_s, title, body, payload_json) =
                    row.map_err(|e| PortError::Storage(e.to_string()))?;
                let node = decode_node_row(&id, &status_s, &privacy_s, title, body, &payload_json)?;
                graph.upsert_node(node)?;
            }
        }

        {
            let mut stmt = conn
                .prepare(
                    "SELECT id, kind, from_id, to_id, rank, note
                     FROM edges ORDER BY id ASC",
                )
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i32>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                })
                .map_err(|e| PortError::Storage(e.to_string()))?;

            for row in rows {
                let (id, kind_s, from_id, to_id, rank, note) =
                    row.map_err(|e| PortError::Storage(e.to_string()))?;
                let edge = GraphEdge {
                    id: EdgeId(id),
                    kind: EdgeKind::parse(&kind_s)?,
                    from: NodeId(from_id),
                    to: NodeId(to_id),
                    rank,
                    note,
                };
                graph.upsert_edge(edge)?;
            }
        }

        Ok(graph)
    }

    fn commit_mutation(
        &self,
        nodes: &[GraphNode],
        edges: &[GraphEdge],
        audit_note: &str,
    ) -> Result<(), PortError> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| PortError::Storage(format!("mutex poisoned: {e}")))?;
        let tx = conn
            .transaction()
            .map_err(|e| PortError::Storage(e.to_string()))?;

        {
            let mut upsert_node = tx
                .prepare(
                    "INSERT INTO nodes (id, kind, status, privacy, title, body, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(id) DO UPDATE SET
                        kind = excluded.kind,
                        status = excluded.status,
                        privacy = excluded.privacy,
                        title = excluded.title,
                        body = excluded.body,
                        payload_json = excluded.payload_json",
                )
                .map_err(|e| PortError::Storage(e.to_string()))?;

            let mut del_fts = tx
                .prepare("DELETE FROM nodes_fts WHERE id = ?1")
                .map_err(|e| PortError::Storage(e.to_string()))?;
            let mut ins_fts = tx
                .prepare("INSERT INTO nodes_fts (id, title, body) VALUES (?1, ?2, ?3)")
                .map_err(|e| PortError::Storage(e.to_string()))?;

            for node in nodes {
                let payload_json = serde_json::to_string(&node.payload)
                    .map_err(|e| PortError::Storage(e.to_string()))?;
                upsert_node
                    .execute(params![
                        node.id.0,
                        node.kind().as_str(),
                        node.status.as_str(),
                        node.privacy.as_str(),
                        node.title,
                        node.body,
                        payload_json,
                    ])
                    .map_err(|e| PortError::Storage(e.to_string()))?;
                del_fts
                    .execute(params![node.id.0])
                    .map_err(|e| PortError::Storage(e.to_string()))?;
                ins_fts
                    .execute(params![node.id.0, node.title, node.body])
                    .map_err(|e| PortError::Storage(e.to_string()))?;
            }
        }

        {
            let mut upsert_edge = tx
                .prepare(
                    "INSERT INTO edges (id, kind, from_id, to_id, rank, note)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(id) DO UPDATE SET
                        kind = excluded.kind,
                        from_id = excluded.from_id,
                        to_id = excluded.to_id,
                        rank = excluded.rank,
                        note = excluded.note",
                )
                .map_err(|e| PortError::Storage(e.to_string()))?;

            for edge in edges {
                upsert_edge
                    .execute(params![
                        edge.id.0,
                        edge.kind.as_str(),
                        edge.from.0,
                        edge.to.0,
                        edge.rank,
                        edge.note,
                    ])
                    .map_err(|e| PortError::Storage(e.to_string()))?;
            }
        }

        tx.execute(
            "INSERT INTO mutations_log (audit_note, node_count, edge_count)
             VALUES (?1, ?2, ?3)",
            params![
                audit_note,
                i64::try_from(nodes.len()).unwrap_or(i64::MAX),
                i64::try_from(edges.len()).unwrap_or(i64::MAX),
            ],
        )
        .map_err(|e| PortError::Storage(e.to_string()))?;

        tx.commit().map_err(|e| PortError::Storage(e.to_string()))
    }

    fn search_nodes(&self, query: &str) -> Result<Vec<GraphNode>, PortError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self
            .conn
            .lock()
            .map_err(|e| PortError::Storage(format!("mutex poisoned: {e}")))?;
        let mut stmt = conn
            .prepare(
                "SELECT n.id, n.status, n.privacy, n.title, n.body, n.payload_json
                 FROM nodes_fts f
                 JOIN nodes n ON n.id = f.id
                 WHERE nodes_fts MATCH ?1
                 ORDER BY bm25(nodes_fts), n.id ASC",
            )
            .map_err(|e| PortError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![trimmed], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| PortError::Storage(e.to_string()))?;

        let mut results = Vec::new();
        for row in rows {
            let (id, status_s, privacy_s, title, body, payload_json) =
                row.map_err(|e| PortError::Storage(e.to_string()))?;
            results.push(decode_node_row(
                &id,
                &status_s,
                &privacy_s,
                title,
                body,
                &payload_json,
            )?);
        }
        Ok(results)
    }

    fn lineage(&self, node_id: &str) -> Result<Vec<NodeId>, PortError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| PortError::Storage(format!("mutex poisoned: {e}")))?;
        let mut stmt = conn
            .prepare(
                "WITH RECURSIVE chain(id, depth) AS (
                    SELECT ?1, 0
                    UNION
                    SELECT e.to_id, c.depth + 1
                    FROM edges e
                    JOIN chain c ON e.from_id = c.id
                    WHERE e.kind IN ('supersedes', 'evidenced_by')
                      AND c.depth < 32
                )
                SELECT id FROM chain ORDER BY depth ASC, id ASC",
            )
            .map_err(|e| PortError::Storage(e.to_string()))?;

        let rows = stmt
            .query_map(params![node_id], |row| row.get::<_, String>(0))
            .map_err(|e| PortError::Storage(e.to_string()))?;

        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for row in rows {
            let id = row.map_err(|e| PortError::Storage(e.to_string()))?;
            if seen.insert(id.clone()) {
                out.push(NodeId(id));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_graph_fts5_search_and_recursive_lineage() {
        let store = SqliteGraphStore::open_in_memory().unwrap();
        store.init_schema().unwrap();

        let fixture = CareerGraph::synthetic_fixture();
        let nodes: Vec<_> = fixture.nodes.values().cloned().collect();
        let edges: Vec<_> = fixture.edges.values().cloned().collect();
        store
            .commit_mutation(&nodes, &edges, "seed synthetic fixture")
            .unwrap();

        let loaded = store.load_graph().unwrap();
        assert_eq!(loaded.nodes.len(), fixture.nodes.len());
        assert_eq!(loaded.edges.len(), fixture.edges.len());

        let hits = store.search_nodes("OpenTelemetry").unwrap();
        assert!(!hits.is_empty());
        assert!(hits.iter().any(|n| n.id.0 == "ach:otel-pipeline"));

        // Add a provenance source + supersedes chain and verify recursive lineage.
        let src = GraphNode {
            id: NodeId("src:notes-1".into()),
            status: NodeStatus::Verified,
            privacy: PrivacyTier::Direct,
            title: "Notes".into(),
            body: "raw notes".into(),
            payload: NodePayload::SourceArtifact {
                label: "notes.md".into(),
                sha256_hex: "abc123".into(),
                excerpt: "cut latency".into(),
            },
        };
        let newer = GraphNode {
            id: NodeId("ach:otel-v2".into()),
            status: NodeStatus::Verified,
            privacy: PrivacyTier::Public,
            title: "OpenTelemetry v2".into(),
            body: "Updated telemetry achievement".into(),
            payload: NodePayload::Achievement {
                text: "Updated telemetry achievement".into(),
                metric: None,
            },
        };
        let e_sup = GraphEdge {
            id: EdgeId("e:sup:otel".into()),
            kind: EdgeKind::Supersedes,
            from: NodeId("ach:otel-v2".into()),
            to: NodeId("ach:otel-pipeline".into()),
            rank: 0,
            note: None,
        };
        let e_ev = GraphEdge {
            id: EdgeId("e:ev:otel".into()),
            kind: EdgeKind::EvidencedBy,
            from: NodeId("ach:otel-pipeline".into()),
            to: NodeId("src:notes-1".into()),
            rank: 0,
            note: None,
        };
        store
            .commit_mutation(&[src, newer], &[e_sup, e_ev], "lineage test")
            .unwrap();

        let lineage = store.lineage("ach:otel-v2").unwrap();
        assert_eq!(
            lineage,
            vec![
                NodeId("ach:otel-v2".into()),
                NodeId("ach:otel-pipeline".into()),
                NodeId("src:notes-1".into()),
            ]
        );
    }

    #[test]
    fn enforces_foreign_key_constraints() {
        let store = SqliteGraphStore::open_in_memory().unwrap();
        store.init_schema().unwrap();
        let dangling = GraphEdge {
            id: EdgeId("e:dangling".into()),
            kind: EdgeKind::Delivered,
            from: NodeId("missing:a".into()),
            to: NodeId("missing:b".into()),
            rank: 0,
            note: None,
        };
        let err = store.commit_mutation(&[], &[dangling], "dangling").unwrap_err();
        assert!(matches!(err, PortError::Storage(_)));
    }
}
