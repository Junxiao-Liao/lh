use rust_i18n::t;

use crate::store::{SessionId, TimestampMs, failure};

use super::{
    citation_check::ATTRIBUTION_NOTE,
    citation_types::{CitationVerdictKind, ClaimVerification, VerificationReport},
    database::ResearchDatabase,
    error::ResearchError,
    orm::{
        ResearchGapRow, ResearchPassageRow, ResearchRunRow, ResearchSourceRow, ResearchStepRow,
        ResearchVerificationRow,
    },
    strings::{
        OPERATION_READ_GAPS, OPERATION_READ_PASSAGES, OPERATION_READ_RUN, OPERATION_READ_SOURCES,
        OPERATION_READ_STEPS, OPERATION_READ_VERIFICATIONS, OPERATION_WRITE_GAP,
        OPERATION_WRITE_PASSAGE, OPERATION_WRITE_RUN, OPERATION_WRITE_SOURCE, OPERATION_WRITE_STEP,
        OPERATION_WRITE_VERIFICATION,
    },
    types::{
        GapRecord, GapStatus, PassageId, PassageRecord, ResearchDepth, ResearchRunId,
        ResearchRunRecord, ResearchRunState, SourceKind, SourceRecord, SourceStatus, StepRecord,
        StepState, StopReason,
    },
};

#[derive(Clone)]
pub struct ResearchStore {
    database: ResearchDatabase,
}

impl ResearchStore {
    pub fn new(database: &ResearchDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn create_run(&self, record: &ResearchRunRecord) -> Result<(), ResearchError> {
        let mut db = self.database.db();
        let outline_json = if record.outline.is_empty() {
            None
        } else {
            serde_json::to_string(&record.outline).ok()
        };
        toasty::create!(ResearchRunRow {
            run_id: record.run_id.as_str(),
            question: record.question.as_str(),
            depth: record.depth.as_str(),
            parent_session_id: record
                .parent_session_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            context_brief: record.context_brief.clone(),
            parallel: record.parallel,
            token_budget: record.token_budget as i64,
            reserve_percent: i64::from(record.reserve_percent),
            max_rounds: i64::from(record.max_rounds),
            max_parallel_scouts: record.max_parallel_scouts as i64,
            max_fetches_per_round: record.max_fetches_per_round as i64,
            max_tool_calls: i64::from(record.max_tool_calls),
            max_no_progress: i64::from(record.max_no_progress),
            max_failed_attempts: i64::from(record.max_failed_attempts),
            state: record.state.as_str(),
            stop_reason: record.stop_reason.map(|reason| reason.as_str().to_owned()),
            current_round: i64::from(record.current_round),
            consecutive_no_progress: i64::from(record.consecutive_no_progress),
            consecutive_failures: i64::from(record.consecutive_failures),
            outline_json,
            report_markdown: record.report_markdown.clone(),
            report_json: record.report_json.clone(),
            created_at_ms: record.created_at,
            updated_at_ms: record.updated_at,
            ended_at_ms: record.ended_at,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<ResearchError>(
            self.database.path(),
            t!(OPERATION_WRITE_RUN).to_string(),
        ))?;
        Ok(())
    }

    pub async fn run(&self) -> Result<Option<ResearchRunRecord>, ResearchError> {
        let mut db = self.database.db();
        let row = ResearchRunRow::filter_by_run_id(self.database.run_id().as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_RUN).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    pub async fn update_run(&self, record: &ResearchRunRecord) -> Result<(), ResearchError> {
        let mut db = self.database.db();
        let outline_json = if record.outline.is_empty() {
            None
        } else {
            serde_json::to_string(&record.outline).ok()
        };
        ResearchRunRow::filter_by_run_id(record.run_id.as_str())
            .update()
            .state(record.state.as_str())
            .stop_reason(record.stop_reason.map(|reason| reason.as_str().to_owned()))
            .current_round(i64::from(record.current_round))
            .consecutive_no_progress(i64::from(record.consecutive_no_progress))
            .consecutive_failures(i64::from(record.consecutive_failures))
            .outline_json(outline_json)
            .report_markdown(record.report_markdown.clone())
            .report_json(record.report_json.clone())
            .updated_at_ms(record.updated_at)
            .ended_at_ms(record.ended_at)
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_WRITE_RUN).to_string(),
            ))?;
        Ok(())
    }

    pub async fn upsert_gap(&self, gap: &GapRecord) -> Result<(), ResearchError> {
        let mut db = self.database.db();
        let existing = ResearchGapRow::filter_by_gap_id(gap.gap_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_GAPS).to_string(),
            ))?;
        if existing.is_empty() {
            toasty::create!(ResearchGapRow {
                gap_id: gap.gap_id.as_str(),
                description: gap.description.as_str(),
                priority: i64::from(gap.priority),
                status: gap.status.as_str(),
                evidence_summary: gap.evidence_summary.clone(),
                created_round: i64::from(gap.created_round),
                updated_round: i64::from(gap.updated_round),
            })
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_WRITE_GAP).to_string(),
            ))?;
        } else {
            ResearchGapRow::filter_by_gap_id(gap.gap_id.as_str())
                .update()
                .description(gap.description.as_str())
                .priority(i64::from(gap.priority))
                .status(gap.status.as_str())
                .evidence_summary(gap.evidence_summary.clone())
                .updated_round(i64::from(gap.updated_round))
                .exec(&mut db)
                .await
                .map_err(failure::<ResearchError>(
                    self.database.path(),
                    t!(OPERATION_WRITE_GAP).to_string(),
                ))?;
        }
        Ok(())
    }

    pub async fn gaps(&self) -> Result<Vec<GapRecord>, ResearchError> {
        let mut db = self.database.db();
        let rows = ResearchGapRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_GAPS).to_string(),
            ))?;
        let mut gaps: Vec<GapRecord> = rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;
        gaps.sort_by(|left, right| {
            left.priority
                .cmp(&right.priority)
                .then_with(|| left.gap_id.cmp(&right.gap_id))
        });
        Ok(gaps)
    }

    pub async fn source(
        &self,
        canonical_locator: &str,
    ) -> Result<Option<SourceRecord>, ResearchError> {
        let mut db = self.database.db();
        let row = ResearchSourceRow::filter_by_canonical_locator(canonical_locator)
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_SOURCES).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    pub async fn sources(&self) -> Result<Vec<SourceRecord>, ResearchError> {
        let mut db = self.database.db();
        let rows = ResearchSourceRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_SOURCES).to_string(),
            ))?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn upsert_source(&self, source: &SourceRecord) -> Result<(), ResearchError> {
        let mut db = self.database.db();
        let existing = ResearchSourceRow::filter_by_canonical_locator(&source.canonical_locator)
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_SOURCES).to_string(),
            ))?;
        if existing.is_empty() {
            toasty::create!(ResearchSourceRow {
                canonical_locator: source.canonical_locator.as_str(),
                raw_locator: source.raw_locator.as_str(),
                source_kind: source.source_kind.as_str(),
                tool_name: source.tool_name.as_str(),
                title: source.title.clone(),
                status: source.status.as_str(),
                http_status: source.http_status.map(i64::from),
                revision: source.revision.clone(),
                error_detail: source.error_detail.clone(),
                fetched_at_ms: source.fetched_at,
            })
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_WRITE_SOURCE).to_string(),
            ))?;
        } else {
            ResearchSourceRow::filter_by_canonical_locator(&source.canonical_locator)
                .update()
                .raw_locator(source.raw_locator.as_str())
                .source_kind(source.source_kind.as_str())
                .tool_name(source.tool_name.as_str())
                .title(source.title.clone())
                .status(source.status.as_str())
                .http_status(source.http_status.map(i64::from))
                .revision(source.revision.clone())
                .error_detail(source.error_detail.clone())
                .fetched_at_ms(source.fetched_at)
                .exec(&mut db)
                .await
                .map_err(failure::<ResearchError>(
                    self.database.path(),
                    t!(OPERATION_WRITE_SOURCE).to_string(),
                ))?;
        }
        Ok(())
    }

    pub async fn record_passage(&self, passage: &PassageRecord) -> Result<bool, ResearchError> {
        let mut db = self.database.db();
        let existing = ResearchPassageRow::filter_by_passage_id(passage.passage_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_PASSAGES).to_string(),
            ))?;
        if !existing.is_empty() {
            return Ok(false);
        }
        toasty::create!(ResearchPassageRow {
            passage_id: passage.passage_id.as_str(),
            canonical_locator: passage.canonical_locator.as_str(),
            source_kind: passage.source_kind.as_str(),
            title: passage.title.clone(),
            excerpt_span: passage.excerpt_span.as_str(),
            byte_len: passage.byte_len as i64,
            file_rel_path: passage.file_rel_path.as_str(),
            created_at_ms: passage.created_at,
        })
        .exec(&mut db)
        .await
        .map_err(failure::<ResearchError>(
            self.database.path(),
            t!(OPERATION_WRITE_PASSAGE).to_string(),
        ))?;
        Ok(true)
    }

    pub async fn passage(
        &self,
        passage_id: &PassageId,
    ) -> Result<Option<PassageRecord>, ResearchError> {
        let mut db = self.database.db();
        let row = ResearchPassageRow::filter_by_passage_id(passage_id.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_PASSAGES).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    pub async fn passages(&self) -> Result<Vec<PassageRecord>, ResearchError> {
        let mut db = self.database.db();
        let rows = ResearchPassageRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_PASSAGES).to_string(),
            ))?;
        let mut passages: Vec<PassageRecord> = rows
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;
        passages.sort_by(|left, right| {
            left.created_at
                .0
                .cmp(&right.created_at.0)
                .then_with(|| left.passage_id.as_str().cmp(right.passage_id.as_str()))
        });
        Ok(passages)
    }

    pub async fn step(&self, step_key: &str) -> Result<Option<StepRecord>, ResearchError> {
        let mut db = self.database.db();
        let row = ResearchStepRow::filter_by_step_key(step_key)
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_STEPS).to_string(),
            ))?
            .into_iter()
            .next();
        row.map(TryInto::try_into).transpose()
    }

    pub async fn steps(&self) -> Result<Vec<StepRecord>, ResearchError> {
        let mut db = self.database.db();
        let rows = ResearchStepRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_STEPS).to_string(),
            ))?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn record_step(&self, step: &StepRecord) -> Result<(), ResearchError> {
        let mut db = self.database.db();
        let existing = ResearchStepRow::filter_by_step_key(step.step_key.as_str())
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_STEPS).to_string(),
            ))?;
        if existing.is_empty() {
            toasty::create!(ResearchStepRow {
                step_key: step.step_key.as_str(),
                phase: step.phase.as_str(),
                round_index: i64::from(step.round_index),
                state: step.state.as_str(),
                tokens_spent: step.tokens_spent as i64,
                tokens_estimated: step.tokens_estimated,
                tool_calls: i64::from(step.tool_calls),
                result_payload: step.result_payload.clone(),
                created_at_ms: step.created_at,
            })
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_WRITE_STEP).to_string(),
            ))?;
        } else {
            ResearchStepRow::filter_by_step_key(step.step_key.as_str())
                .update()
                .phase(step.phase.as_str())
                .round_index(i64::from(step.round_index))
                .state(step.state.as_str())
                .tokens_spent(step.tokens_spent as i64)
                .tokens_estimated(step.tokens_estimated)
                .tool_calls(i64::from(step.tool_calls))
                .result_payload(step.result_payload.clone())
                .created_at_ms(step.created_at)
                .exec(&mut db)
                .await
                .map_err(failure::<ResearchError>(
                    self.database.path(),
                    t!(OPERATION_WRITE_STEP).to_string(),
                ))?;
        }
        Ok(())
    }

    pub async fn record_verifications(
        &self,
        report: &VerificationReport,
    ) -> Result<(), ResearchError> {
        let mut db = self.database.db();
        for claim in &report.claims {
            let cited_passages_json =
                serde_json::to_string(&claim.cited_passages).unwrap_or_else(|_| "[]".to_owned());
            toasty::create!(ResearchVerificationRow {
                pass_number: i64::from(report.pass_number),
                section_heading: claim.section_heading.as_str(),
                claim_text: claim.claim_text.as_str(),
                verdict: claim.verdict.as_str(),
                cited_passages_json: cited_passages_json.as_str(),
                rationale: claim.rationale.as_str(),
            })
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_WRITE_VERIFICATION).to_string(),
            ))?;
        }
        Ok(())
    }

    pub async fn latest_verification(&self) -> Result<Option<VerificationReport>, ResearchError> {
        let mut db = self.database.db();
        let rows = ResearchVerificationRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<ResearchError>(
                self.database.path(),
                t!(OPERATION_READ_VERIFICATIONS).to_string(),
            ))?;
        if rows.is_empty() {
            return Ok(None);
        }
        let max_pass = rows.iter().map(|row| row.pass_number).max().unwrap_or(0);
        let mut matched: Vec<ResearchVerificationRow> = rows
            .into_iter()
            .filter(|row| row.pass_number == max_pass)
            .collect();
        matched.sort_by_key(|row| row.claim_seq);
        let mut claims = Vec::with_capacity(matched.len());
        for row in matched {
            let verdict = CitationVerdictKind::parse(&row.verdict).ok_or_else(|| {
                ResearchError::InvalidVerdict {
                    value: row.verdict.clone(),
                }
            })?;
            let cited_passages: Vec<String> =
                serde_json::from_str(&row.cited_passages_json).unwrap_or_default();
            claims.push(ClaimVerification {
                section_heading: row.section_heading,
                claim_text: row.claim_text,
                cited_passages,
                verdict,
                rationale: row.rationale,
            });
        }
        Ok(Some(VerificationReport {
            pass_number: max_pass.max(0) as u32,
            claims,
            attribution_note: ATTRIBUTION_NOTE.to_owned(),
        }))
    }

    pub async fn reconcile_interrupted(&self, now: TimestampMs) -> Result<bool, ResearchError> {
        let Some(mut run) = self.run().await? else {
            return Ok(false);
        };
        if run.state != ResearchRunState::Running {
            return Ok(false);
        }
        run.state = ResearchRunState::Interrupted;
        run.stop_reason = Some(StopReason::Interrupted);
        run.updated_at = now;
        run.ended_at = Some(now);
        self.update_run(&run).await?;
        Ok(true)
    }
}

impl TryFrom<ResearchRunRow> for ResearchRunRecord {
    type Error = ResearchError;

    fn try_from(row: ResearchRunRow) -> Result<Self, Self::Error> {
        let outline: Vec<String> = row
            .outline_json
            .as_deref()
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default();
        Ok(Self {
            run_id: ResearchRunId::new(row.run_id)?,
            question: row.question,
            depth: ResearchDepth::parse(&row.depth).ok_or_else(|| {
                ResearchError::InvalidDepth {
                    value: row.depth.clone(),
                }
            })?,
            parent_session_id: row
                .parent_session_id
                .map(SessionId::new)
                .transpose()?,
            context_brief: row.context_brief,
            parallel: row.parallel,
            token_budget: row.token_budget.max(0) as u64,
            reserve_percent: row.reserve_percent.clamp(0, 50) as u8,
            max_rounds: row.max_rounds.max(0) as u32,
            max_parallel_scouts: row.max_parallel_scouts.max(1) as usize,
            max_fetches_per_round: row.max_fetches_per_round.max(1) as usize,
            max_tool_calls: row.max_tool_calls.max(1) as u32,
            max_no_progress: row.max_no_progress.max(1) as u32,
            max_failed_attempts: row.max_failed_attempts.max(1) as u32,
            state: ResearchRunState::parse(&row.state).ok_or_else(|| {
                ResearchError::InvalidState {
                    value: row.state.clone(),
                }
            })?,
            stop_reason: row
                .stop_reason
                .as_deref()
                .map(|value| {
                    StopReason::parse(value).ok_or_else(|| ResearchError::InvalidStopReason {
                        value: value.to_owned(),
                    })
                })
                .transpose()?,
            current_round: row.current_round.max(0) as u32,
            consecutive_no_progress: row.consecutive_no_progress.max(0) as u32,
            consecutive_failures: row.consecutive_failures.max(0) as u32,
            outline,
            report_markdown: row.report_markdown,
            report_json: row.report_json,
            created_at: row.created_at_ms,
            updated_at: row.updated_at_ms,
            ended_at: row.ended_at_ms,
        })
    }
}

impl TryFrom<ResearchGapRow> for GapRecord {
    type Error = ResearchError;

    fn try_from(row: ResearchGapRow) -> Result<Self, Self::Error> {
        Ok(Self {
            gap_id: row.gap_id,
            description: row.description,
            priority: row.priority.max(0) as u32,
            status: GapStatus::parse(&row.status).ok_or_else(|| {
                ResearchError::InvalidGapStatus {
                    value: row.status.clone(),
                }
            })?,
            evidence_summary: row.evidence_summary,
            created_round: row.created_round.max(0) as u32,
            updated_round: row.updated_round.max(0) as u32,
        })
    }
}

impl TryFrom<ResearchSourceRow> for SourceRecord {
    type Error = ResearchError;

    fn try_from(row: ResearchSourceRow) -> Result<Self, Self::Error> {
        Ok(Self {
            canonical_locator: row.canonical_locator,
            raw_locator: row.raw_locator,
            source_kind: SourceKind::parse(&row.source_kind).ok_or_else(|| {
                ResearchError::InvalidSourceKind {
                    value: row.source_kind.clone(),
                }
            })?,
            tool_name: row.tool_name,
            title: row.title,
            status: SourceStatus::parse(&row.status).ok_or_else(|| {
                ResearchError::InvalidSourceStatus {
                    value: row.status.clone(),
                }
            })?,
            http_status: row.http_status.and_then(|value| u16::try_from(value).ok()),
            revision: row.revision,
            error_detail: row.error_detail,
            fetched_at: row.fetched_at_ms,
        })
    }
}

impl TryFrom<ResearchPassageRow> for PassageRecord {
    type Error = ResearchError;

    fn try_from(row: ResearchPassageRow) -> Result<Self, Self::Error> {
        Ok(Self {
            passage_id: PassageId::new(row.passage_id)?,
            canonical_locator: row.canonical_locator,
            source_kind: SourceKind::parse(&row.source_kind).ok_or_else(|| {
                ResearchError::InvalidSourceKind {
                    value: row.source_kind.clone(),
                }
            })?,
            title: row.title,
            excerpt_span: row.excerpt_span,
            byte_len: row.byte_len.max(0) as u64,
            file_rel_path: row.file_rel_path,
            created_at: row.created_at_ms,
        })
    }
}

impl TryFrom<ResearchStepRow> for StepRecord {
    type Error = ResearchError;

    fn try_from(row: ResearchStepRow) -> Result<Self, Self::Error> {
        Ok(Self {
            step_key: row.step_key,
            phase: row.phase,
            round_index: row.round_index.max(0) as u32,
            state: StepState::parse(&row.state).ok_or_else(|| ResearchError::InvalidStepState {
                value: row.state.clone(),
            })?,
            tokens_spent: row.tokens_spent.max(0) as u64,
            tokens_estimated: row.tokens_estimated,
            tool_calls: row.tool_calls.max(0) as u32,
            result_payload: row.result_payload,
            created_at: row.created_at_ms,
        })
    }
}
