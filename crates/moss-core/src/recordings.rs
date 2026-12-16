use crate::Store;
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioSource {
    #[default]
    MicAndSystem,
    MicOnly,
}

impl AudioSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MicAndSystem => "mic_and_system",
            Self::MicOnly => "mic_only",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "mic_only" => Self::MicOnly,
            _ => Self::MicAndSystem,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordingStatus {
    Recording,
    Processing,
    #[default]
    Saved,
    Failed,
}

impl RecordingStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recording => "recording",
            Self::Processing => "processing",
            Self::Saved => "saved",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "recording" => Self::Recording,
            "processing" => Self::Processing,
            "failed" => Self::Failed,
            _ => Self::Saved,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Recording {
    pub id: String,
    pub page_id: String,
    pub workspace_id: String,
    pub created_at: String,
    pub duration_ms: u64,
    #[serde(default)]
    pub source: AudioSource,
    #[serde(default)]
    pub status: RecordingStatus,
    #[serde(default)]
    pub summary_applied: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TranscriptSegment {
    pub id: String,
    pub recording_id: String,
    pub sort_order: i64,
    pub start_ms: u64,
    pub end_ms: u64,
    /// 0 = local microphone, 1 = macOS system audio tap.
    pub channel: u8,
    pub text: String,
}

fn invalid(msg: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(msg.to_owned())
}

pub(crate) fn install_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS recordings(
            id TEXT PRIMARY KEY,
            page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            source TEXT NOT NULL DEFAULT 'mic_and_system',
            status TEXT NOT NULL DEFAULT 'saved',
            summary_applied INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS recordings_page ON recordings(page_id, created_at DESC, id);
        CREATE INDEX IF NOT EXISTS recordings_workspace ON recordings(workspace_id);

        CREATE TABLE IF NOT EXISTS transcript_segments(
            id TEXT PRIMARY KEY,
            recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
            sort_order INTEGER NOT NULL,
            start_ms INTEGER NOT NULL,
            end_ms INTEGER NOT NULL,
            channel INTEGER NOT NULL DEFAULT 0,
            text TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS transcript_segments_rec ON transcript_segments(recording_id, sort_order);

        CREATE TRIGGER IF NOT EXISTS transcript_search_delete AFTER DELETE ON transcript_segments BEGIN
            DELETE FROM search_fts
            WHERE search_fts MATCH ('key : \"' || replace('transcript:' || old.id, '\"', '\"\"') || '\"')
              AND key = 'transcript:' || old.id;
        END;",
    )?;
    Ok(())
}

impl Store {
    pub fn list_page_recordings(&self, page_id: &str) -> Result<Vec<Recording>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, page_id, workspace_id, created_at, duration_ms, source, status, summary_applied
             FROM recordings
             WHERE page_id=?1
             ORDER BY created_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([page_id], |r| {
            Ok(Recording {
                id: r.get(0)?,
                page_id: r.get(1)?,
                workspace_id: r.get(2)?,
                created_at: r.get(3)?,
                duration_ms: r.get::<_, i64>(4)?.max(0) as u64,
                source: AudioSource::parse(&r.get::<_, String>(5)?),
                status: RecordingStatus::parse(&r.get::<_, String>(6)?),
                summary_applied: r.get::<_, i64>(7)? != 0,
            })
        })?;
        rows.collect()
    }

    pub fn get_recording_segments(&self, recording_id: &str) -> Result<Vec<TranscriptSegment>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, recording_id, sort_order, start_ms, end_ms, channel, text
             FROM transcript_segments
             WHERE recording_id=?1
             ORDER BY sort_order ASC, start_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map([recording_id], |r| {
            Ok(TranscriptSegment {
                id: r.get(0)?,
                recording_id: r.get(1)?,
                sort_order: r.get(2)?,
                start_ms: r.get::<_, i64>(3)?.max(0) as u64,
                end_ms: r.get::<_, i64>(4)?.max(0) as u64,
                channel: r.get::<_, i64>(5)?.clamp(0, 255) as u8,
                text: r.get(6)?,
            })
        })?;
        rows.collect()
    }

    pub fn save_recording(
        &mut self,
        recording: &Recording,
        segments: &[TranscriptSegment],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        let page = crate::search::page(&tx, &recording.page_id)?
            .ok_or_else(|| invalid("recording page not found"))?;
        if page.deleted_at.is_some() {
            return Err(invalid("cannot save recording on a trashed page"));
        }
        tx.execute(
            "INSERT INTO recordings(id, page_id, workspace_id, created_at, duration_ms, source, status, summary_applied)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               duration_ms=excluded.duration_ms,
               source=excluded.source,
               status=excluded.status,
               summary_applied=excluded.summary_applied",
            params![
                recording.id,
                recording.page_id,
                recording.workspace_id,
                recording.created_at,
                recording.duration_ms as i64,
                recording.source.as_str(),
                recording.status.as_str(),
                i64::from(recording.summary_applied),
            ],
        )?;
        tx.execute(
            "DELETE FROM transcript_segments WHERE recording_id=?1",
            [&recording.id],
        )?;
        {
            let mut seg_stmt = tx.prepare_cached(
                "INSERT INTO transcript_segments(id, recording_id, sort_order, start_ms, end_ms, channel, text)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            let mut fts_stmt = tx.prepare_cached(
                "INSERT INTO search_fts(key, page_id, workspace_id, body) VALUES(?1, ?2, ?3, ?4)",
            )?;
            for (idx, seg) in segments.iter().enumerate() {
                seg_stmt.execute(params![
                    seg.id,
                    recording.id,
                    idx as i64,
                    seg.start_ms as i64,
                    seg.end_ms as i64,
                    i64::from(seg.channel),
                    seg.text,
                ])?;
                let body = seg.text.trim();
                if !body.is_empty() {
                    fts_stmt.execute(params![
                        format!("transcript:{}", seg.id),
                        page.id,
                        page.workspace_id,
                        body,
                    ])?;
                }
            }
        }
        tx.commit()
    }

    /// Appends delta transcript segments to an existing recording without
    /// rewriting `created_at` or touching existing segments.
    ///
    /// Each input segment's `start_ms` and `end_ms` are treated as relative to
    /// the appended take and shifted by the recording's prior `duration_ms`.
    /// `recording_id` and `sort_order` are assigned by this method.
    pub fn append_recording_segments(
        &self,
        recording_id: &str,
        added_duration_ms: u64,
        summary_applied: bool,
        new_segments: &[TranscriptSegment],
    ) -> Result<Recording> {
        let tx = self.conn.unchecked_transaction()?;
        let mut current: Recording = tx
            .query_row(
                "SELECT id, page_id, workspace_id, created_at, duration_ms, source, status, summary_applied
                 FROM recordings
                 WHERE id=?1",
                [recording_id],
                |r| {
                    Ok(Recording {
                        id: r.get(0)?,
                        page_id: r.get(1)?,
                        workspace_id: r.get(2)?,
                        created_at: r.get(3)?,
                        duration_ms: r.get::<_, i64>(4)?.max(0) as u64,
                        source: AudioSource::parse(&r.get::<_, String>(5)?),
                        status: RecordingStatus::parse(&r.get::<_, String>(6)?),
                        summary_applied: r.get::<_, i64>(7)? != 0,
                    })
                },
            )
            .optional()?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let page = crate::search::page(&tx, &current.page_id)?
            .ok_or_else(|| invalid("recording page not found"))?;
        if page.deleted_at.is_some() {
            return Err(invalid("cannot append to recording on a trashed page"));
        }

        let max_sort_order: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) FROM transcript_segments WHERE recording_id=?1",
            [recording_id],
            |r| r.get(0),
        )?;

        let prior_duration_ms = current.duration_ms;
        let updated_duration_ms = prior_duration_ms.saturating_add(added_duration_ms);
        let updated_summary_applied = current.summary_applied || summary_applied;

        tx.execute(
            "UPDATE recordings SET duration_ms=?1, summary_applied=?2 WHERE id=?3",
            params![
                updated_duration_ms.min(i64::MAX as u64) as i64,
                i64::from(updated_summary_applied),
                recording_id,
            ],
        )?;

        {
            let mut seg_stmt = tx.prepare_cached(
                "INSERT INTO transcript_segments(id, recording_id, sort_order, start_ms, end_ms, channel, text)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            let mut fts_stmt = tx.prepare_cached(
                "INSERT INTO search_fts(key, page_id, workspace_id, body) VALUES(?1, ?2, ?3, ?4)",
            )?;
            for (idx, seg) in new_segments.iter().enumerate() {
                let sort_order = max_sort_order.saturating_add(1).saturating_add(idx as i64);
                let start_ms = prior_duration_ms.saturating_add(seg.start_ms);
                let end_ms = prior_duration_ms.saturating_add(seg.end_ms);
                seg_stmt.execute(params![
                    seg.id,
                    recording_id,
                    sort_order,
                    start_ms.min(i64::MAX as u64) as i64,
                    end_ms.min(i64::MAX as u64) as i64,
                    i64::from(seg.channel),
                    seg.text,
                ])?;
                let body = seg.text.trim();
                if !body.is_empty() {
                    fts_stmt.execute(params![
                        format!("transcript:{}", seg.id),
                        page.id,
                        page.workspace_id,
                        body,
                    ])?;
                }
            }
        }

        current.duration_ms = updated_duration_ms;
        current.summary_applied = updated_summary_applied;
        tx.commit()?;
        Ok(current)
    }

    pub fn delete_recording(&mut self, recording_id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM recordings WHERE id=?1", [recording_id])?;
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, BlockKind, PageKind, new_id, now};
    use serde_json::json;

    #[test]
    fn recording_save_search_and_delete_round_trip() {
        let mut store = Store::in_memory().unwrap();
        let ws = store.create_workspace("Work", "").unwrap();
        let page = store
            .create_page(&ws.id, None, "Q4 Review", "", PageKind::Document)
            .unwrap();

        let rec = Recording {
            id: new_id(),
            page_id: page.id.clone(),
            workspace_id: ws.id.clone(),
            created_at: now(),
            duration_ms: 42_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: true,
        };
        let seg = TranscriptSegment {
            id: new_id(),
            recording_id: rec.id.clone(),
            sort_order: 0,
            start_ms: 1_500,
            end_ms: 5_000,
            channel: 0,
            text: "Let us benchmark Whisper latency before shipping.".into(),
        };
        store.save_recording(&rec, &[seg]).unwrap();

        let hits = store.search("benchmark", Some(&ws.id), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_id, page.id);
        assert!(!hits[0].snippet.starts_with(": "));

        store.delete_recording(&rec.id).unwrap();
        assert!(store.list_page_recordings(&page.id).unwrap().is_empty());
        assert!(
            store
                .search("benchmark", Some(&ws.id), 10)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn recordings_and_audio_blocks_survive_archive_round_trip() {
        let mut store = Store::in_memory().unwrap();
        let ws = store.create_workspace("Original", "").unwrap();
        let page = store
            .create_page(&ws.id, None, "Standup", "", PageKind::Document)
            .unwrap();

        let rec = Recording {
            id: new_id(),
            page_id: page.id.clone(),
            workspace_id: ws.id.clone(),
            created_at: now(),
            duration_ms: 18_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: false,
        };
        let seg = TranscriptSegment {
            id: new_id(),
            recording_id: rec.id.clone(),
            sort_order: 0,
            start_ms: 0,
            end_ms: 3_000,
            channel: 0,
            text: "Standup archive verification phrase.".into(),
        };
        store.save_recording(&rec, &[seg]).unwrap();

        let mut audio_block = Block::paragraph(&page.id, "Transcript", 0);
        audio_block.kind = BlockKind::Audio;
        audio_block.config = json!({
            "recording_id": rec.id,
            "duration_ms": 18_000,
            "segment_count": 1,
        });
        store.save_blocks(&page.id, &[audio_block]).unwrap();

        let exported = store.export_workspace(&ws.id).unwrap();
        let restored_ws = store.import_workspace(&exported).unwrap();
        assert_ne!(restored_ws.id, ws.id);

        let restored_pages = store.list_pages(&restored_ws.id).unwrap();
        let restored_page = restored_pages
            .iter()
            .find(|p| p.title == "Standup")
            .unwrap();
        let restored_recs = store.list_page_recordings(&restored_page.id).unwrap();
        assert_eq!(restored_recs.len(), 1);
        assert_ne!(restored_recs[0].id, rec.id);

        let restored_blocks = store.get_blocks(&restored_page.id).unwrap();
        assert_eq!(restored_blocks[0].kind, BlockKind::Audio);
        assert_eq!(
            restored_blocks[0].config["recording_id"].as_str(),
            Some(restored_recs[0].id.as_str())
        );

        let restored_segs = store.get_recording_segments(&restored_recs[0].id).unwrap();
        assert_eq!(restored_segs.len(), 1);
        assert_eq!(
            restored_segs[0].text,
            "Standup archive verification phrase."
        );

        let search_hits = store
            .search("verification", Some(&restored_ws.id), 10)
            .unwrap();
        assert_eq!(search_hits.len(), 1);
    }

    #[test]
    fn append_recording_segments_preserves_metadata_shifts_timestamps_and_indexes_delta() {
        let mut store = Store::in_memory().unwrap();
        let ws = store.create_workspace("Work", "").unwrap();
        let page = store
            .create_page(&ws.id, None, "Design Sync", "", PageKind::Document)
            .unwrap();

        let original_created_at = "2026-01-15T10:00:00Z".to_string();
        let rec = Recording {
            id: new_id(),
            page_id: page.id.clone(),
            workspace_id: ws.id.clone(),
            created_at: original_created_at.clone(),
            duration_ms: 10_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: true,
        };
        let initial_segments = vec![
            TranscriptSegment {
                id: new_id(),
                recording_id: rec.id.clone(),
                sort_order: 0,
                start_ms: 0,
                end_ms: 4_000,
                channel: 0,
                text: "Initial alpha architecture discussion.".into(),
            },
            TranscriptSegment {
                id: new_id(),
                recording_id: rec.id.clone(),
                sort_order: 1,
                start_ms: 4_500,
                end_ms: 9_500,
                channel: 1,
                text: "Original system audio reply.".into(),
            },
        ];
        store.save_recording(&rec, &initial_segments).unwrap();

        let delta_segments = vec![
            TranscriptSegment {
                id: new_id(),
                recording_id: "ignored-caller-value".into(),
                sort_order: 99,
                start_ms: 500,
                end_ms: 3_000,
                channel: 0,
                text: "Appended beta followup decision.".into(),
            },
            TranscriptSegment {
                id: new_id(),
                recording_id: String::new(),
                sort_order: 100,
                start_ms: 3_500,
                end_ms: 7_200,
                channel: 1,
                text: "Second take gamma milestone.".into(),
            },
        ];

        let updated = store
            .append_recording_segments(&rec.id, 7_500, false, &delta_segments)
            .unwrap();
        assert_eq!(updated.id, rec.id);
        assert_eq!(updated.created_at, original_created_at);
        assert_eq!(updated.duration_ms, 17_500);
        assert!(updated.summary_applied);

        let listed = store.list_page_recordings(&page.id).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0], updated);

        let all_segments = store.get_recording_segments(&rec.id).unwrap();
        assert_eq!(all_segments.len(), 4);
        assert_eq!(
            all_segments
                .iter()
                .map(|s| s.sort_order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        assert!(all_segments.iter().all(|s| s.recording_id == rec.id));
        assert_eq!(all_segments[0].start_ms, 0);
        assert_eq!(all_segments[0].end_ms, 4_000);
        assert_eq!(all_segments[1].start_ms, 4_500);
        assert_eq!(all_segments[1].end_ms, 9_500);
        assert_eq!(all_segments[2].start_ms, 10_500);
        assert_eq!(all_segments[2].end_ms, 13_000);
        assert_eq!(all_segments[3].start_ms, 13_500);
        assert_eq!(all_segments[3].end_ms, 17_200);

        let original_hits = store.search("alpha", Some(&ws.id), 10).unwrap();
        assert_eq!(original_hits.len(), 1);
        assert_eq!(original_hits[0].page_id, page.id);
        let appended_hits = store.search("gamma", Some(&ws.id), 10).unwrap();
        assert_eq!(appended_hits.len(), 1);
        assert_eq!(appended_hits[0].page_id, page.id);

        // Also verify false | true -> true on a second recording.
        let rec2 = Recording {
            id: new_id(),
            page_id: page.id.clone(),
            workspace_id: ws.id.clone(),
            created_at: original_created_at.clone(),
            duration_ms: 2_000,
            source: AudioSource::MicOnly,
            status: RecordingStatus::Saved,
            summary_applied: false,
        };
        store.save_recording(&rec2, &[]).unwrap();
        let rec2_updated = store
            .append_recording_segments(
                &rec2.id,
                3_000,
                true,
                &[TranscriptSegment {
                    id: new_id(),
                    recording_id: rec2.id.clone(),
                    sort_order: 0,
                    start_ms: 100,
                    end_ms: 900,
                    channel: 0,
                    text: "Delta turn on initially empty recording.".into(),
                }],
            )
            .unwrap();
        assert_eq!(rec2_updated.duration_ms, 5_000);
        assert!(rec2_updated.summary_applied);
        assert_eq!(rec2_updated.created_at, original_created_at);
        let rec2_segs = store.get_recording_segments(&rec2.id).unwrap();
        assert_eq!(rec2_segs.len(), 1);
        assert_eq!(rec2_segs[0].sort_order, 0);
        assert_eq!(rec2_segs[0].start_ms, 2_100);
        assert_eq!(rec2_segs[0].end_ms, 2_900);

        // Missing recording returns QueryReturnedNoRows.
        assert!(matches!(
            store.append_recording_segments("missing-recording-id", 1_000, false, &[]),
            Err(rusqlite::Error::QueryReturnedNoRows)
        ));

        // Trashed page rejects appends without mutating state.
        store.delete_page(&page.id).unwrap();
        assert!(
            store
                .append_recording_segments(&rec.id, 1_000, false, &[])
                .is_err()
        );
        assert_eq!(store.get_recording_segments(&rec.id).unwrap().len(), 4);
    }

    #[test]
    fn audio_block_change_history_round_trips_through_archive() {
        let root = std::env::temp_dir().join(format!("moss-audio-history-{}", new_id()));
        std::fs::create_dir_all(root.join("data")).unwrap();
        let mut store = Store::open(root.join("data/db.sqlite3")).unwrap();
        let ws = store.create_workspace("History Audio", "").unwrap();
        let page = store
            .create_page(&ws.id, None, "Retrospective", "", PageKind::Document)
            .unwrap();

        let rec = Recording {
            id: new_id(),
            page_id: page.id.clone(),
            workspace_id: ws.id.clone(),
            created_at: now(),
            duration_ms: 12_000,
            source: AudioSource::MicAndSystem,
            status: RecordingStatus::Saved,
            summary_applied: false,
        };
        let seg = TranscriptSegment {
            id: new_id(),
            recording_id: rec.id.clone(),
            sort_order: 0,
            start_ms: 0,
            end_ms: 4_000,
            channel: 0,
            text: "Retrospective initial transcript turn.".into(),
        };
        store.save_recording(&rec, &[seg]).unwrap();

        let mut audio_block = Block::paragraph(&page.id, "Transcript", 0);
        audio_block.kind = BlockKind::Audio;
        audio_block.config = json!({
            "recording_id": rec.id,
            "duration_ms": 12_000,
            "segment_count": 1,
        });
        store.save_blocks(&page.id, &[audio_block.clone()]).unwrap();

        // Append a second take and update the Audio block so change_history records
        // both before and after snapshots referencing BlockKind::Audio.
        store
            .append_recording_segments(
                &rec.id,
                8_000,
                true,
                &[TranscriptSegment {
                    id: new_id(),
                    recording_id: rec.id.clone(),
                    sort_order: 0,
                    start_ms: 500,
                    end_ms: 3_500,
                    channel: 1,
                    text: "Retrospective appended transcript turn.".into(),
                }],
            )
            .unwrap();
        audio_block.config = json!({
            "recording_id": rec.id,
            "duration_ms": 20_000,
            "segment_count": 2,
        });
        store.save_blocks(&page.id, &[audio_block.clone()]).unwrap();

        let source_history = store
            .page_history(&ws.id, &page.id, Some(&audio_block.id), None, 20)
            .unwrap();
        assert_eq!(source_history.len(), 2);

        let exported = store.export_workspace(&ws.id).unwrap();
        let restored_ws = store.import_workspace(&exported).unwrap();

        let restored_page = store
            .list_pages(&restored_ws.id)
            .unwrap()
            .into_iter()
            .find(|p| p.title == "Retrospective")
            .unwrap();
        let restored_recs = store.list_page_recordings(&restored_page.id).unwrap();
        assert_eq!(restored_recs.len(), 1);
        let restored_rec = &restored_recs[0];
        assert_ne!(restored_rec.id, rec.id);
        assert_eq!(restored_rec.duration_ms, 20_000);
        assert!(restored_rec.summary_applied);

        let restored_segs = store.get_recording_segments(&restored_rec.id).unwrap();
        assert_eq!(restored_segs.len(), 2);
        assert_eq!(restored_segs[1].start_ms, 12_500);
        assert_eq!(restored_segs[1].end_ms, 15_500);

        let restored_blocks = store.get_blocks(&restored_page.id).unwrap();
        assert_eq!(restored_blocks.len(), 1);
        assert_eq!(restored_blocks[0].kind, BlockKind::Audio);
        assert_eq!(
            restored_blocks[0].config["recording_id"].as_str(),
            Some(restored_rec.id.as_str())
        );

        let restored_history = store
            .page_history(
                &restored_ws.id,
                &restored_page.id,
                Some(&restored_blocks[0].id),
                None,
                20,
            )
            .unwrap();
        assert_eq!(restored_history.len(), 2);
        for entry in &restored_history {
            for snapshot in [entry.before.as_ref(), entry.after.as_ref()]
                .into_iter()
                .flatten()
            {
                assert_eq!(snapshot["kind"].as_str(), Some("audio"));
                assert_eq!(
                    snapshot["config"]["recording_id"].as_str(),
                    Some(restored_rec.id.as_str())
                );
            }
        }

        // Verify binary v2 file archive round-trips cleanly as well.
        let path = root.join("workspace.moss");
        store.export_workspace_to_file(&ws.id, &path).unwrap();
        let file_restored_ws = store.import_workspace_from_file(&path).unwrap();
        let file_page = store
            .list_pages(&file_restored_ws.id)
            .unwrap()
            .into_iter()
            .find(|p| p.title == "Retrospective")
            .unwrap();
        let file_recs = store.list_page_recordings(&file_page.id).unwrap();
        assert_eq!(file_recs.len(), 1);
        assert_ne!(file_recs[0].id, rec.id);
        let file_history = store
            .page_history(&file_restored_ws.id, &file_page.id, None, None, 20)
            .unwrap();
        assert!(file_history.iter().any(|e| {
            e.after
                .as_ref()
                .and_then(|v| v["config"]["recording_id"].as_str())
                == Some(file_recs[0].id.as_str())
        }));
        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }
}
