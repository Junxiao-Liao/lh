use rust_i18n::t;

use super::{
    goal::Goal,
    orm::{ONLY_ROW, SessionGoalRow},
    strings::{OPERATION_CHANGE, OPERATION_READ},
};
use crate::store::{DatabaseError, SessionDatabase, TimestampMs, begin_write_tx, failure};

#[derive(Clone)]
pub(crate) struct SessionGoals {
    database: SessionDatabase,
}

impl SessionGoals {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn current(&self) -> Result<Option<Goal>, DatabaseError> {
        let mut db = self.database.db();
        let rows = SessionGoalRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<DatabaseError>(
                self.database.path(),
                t!(OPERATION_READ).to_string(),
            ))?;
        Ok(rows.into_iter().next().map(Goal::from))
    }

    pub(crate) async fn change<T: Send>(
        &self,
        now: TimestampMs,
        change: impl FnOnce(Option<Goal>) -> (Option<Goal>, T) + Send,
    ) -> Result<(Option<Goal>, T), DatabaseError> {
        let failed =
            || failure::<DatabaseError>(self.database.path(), t!(OPERATION_CHANGE).to_string());
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db).await.map_err(failed())?;
        let before = SessionGoalRow::all()
            .exec(&mut tx)
            .await
            .map_err(failed())?
            .into_iter()
            .next()
            .map(Goal::from);
        let (after, answer) = change(before.clone());
        if after == before {
            return Ok((after, answer));
        }
        let after = after.map(|goal| Goal {
            updated_at: now,
            ..goal
        });
        SessionGoalRow::all()
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failed())?;
        if let Some(goal) = &after {
            toasty::create!(SessionGoalRow {
                id: ONLY_ROW,
                objective: goal.objective.clone(),
                status: goal.status,
                criteria: goal.criteria.clone(),
                progress_note: goal.progress_note.clone(),
                turns: goal.turns,
                max_turns: goal.limits.turns,
                turns_without_progress: goal.turns_without_progress,
                max_turns_without_progress: goal.limits.turns_without_progress,
                stated_max_turns: goal.stated_limits.turns,
                max_tokens: goal.stated_limits.tokens,
                used_tokens: goal.used_tokens,
                tokens_counted_since_ms: goal.tokens_counted_since,
                started_at_ms: goal.started_at,
                updated_at_ms: goal.updated_at,
            })
            .exec(&mut tx)
            .await
            .map_err(failed())?;
        }
        tx.commit().await.map_err(failed())?;
        Ok((after, answer))
    }
}
