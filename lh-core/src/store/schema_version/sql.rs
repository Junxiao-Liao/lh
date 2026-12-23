use rust_i18n::t;

pub(super) async fn rebuild_table_with_canonical_values(
    tx: &mut toasty::Transaction<'_>,
    table: &str,
    value_column: &str,
    replacements: &[(&str, &str)],
) -> toasty::Result<()> {
    if !table_exists(tx, table).await? {
        return Ok(());
    }
    let statement =
        format!("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = '{table}'");
    let rows = toasty::sql::query(&statement).exec(tx).await?;
    let Some(sql) = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(value_as_string)
    else {
        let message = t!(crate::store::strings::MISSING_MIGRATION_DDL, table = table).to_string();
        return Err(toasty::Error::from_args(format_args!("{message}")));
    };
    if !replacements
        .iter()
        .any(|(legacy, _)| sql.contains(&format!("'{legacy}'")))
    {
        if replacements
            .iter()
            .any(|(_, current)| sql.contains(&format!("'{current}'")))
        {
            return Ok(());
        }
        for (legacy, current) in replacements {
            execute(
                tx,
                &format!(
                    "UPDATE {} SET {} = '{current}' WHERE {} = '{legacy}'",
                    quote_identifier(table),
                    quote_identifier(value_column),
                    quote_identifier(value_column)
                ),
            )
            .await?;
        }
        return Ok(());
    }
    let temporary = format!("lh_v2_migration_{table}");
    let mut temporary_sql = sql.replacen(table, &temporary, 1);
    for (legacy, current) in replacements {
        temporary_sql = temporary_sql.replace(&format!("'{legacy}'"), &format!("'{current}'"));
    }
    execute(tx, &temporary_sql).await?;
    let columns = table_columns(tx, table).await?;
    let quoted_columns = columns
        .iter()
        .map(|column| quote_identifier(column))
        .collect::<Vec<_>>()
        .join(", ");
    let selected_columns = columns
        .iter()
        .map(|column| {
            let quoted = quote_identifier(column);
            if column == value_column {
                let cases = replacements
                    .iter()
                    .map(|(legacy, current)| format!("WHEN {quoted} = '{legacy}' THEN '{current}'"))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("CASE {cases} ELSE {quoted} END")
            } else {
                quoted
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    execute(
        tx,
        &format!(
            "INSERT INTO {} ({quoted_columns}) SELECT {selected_columns} FROM {}",
            quote_identifier(&temporary),
            quote_identifier(table)
        ),
    )
    .await?;
    execute(tx, &format!("DROP TABLE {}", quote_identifier(table))).await?;
    execute(
        tx,
        &format!(
            "ALTER TABLE {} RENAME TO {}",
            quote_identifier(&temporary),
            quote_identifier(table)
        ),
    )
    .await?;
    Ok(())
}

pub(super) async fn table_columns(
    tx: &mut toasty::Transaction<'_>,
    table: &str,
) -> toasty::Result<Vec<String>> {
    let statement = format!("PRAGMA table_info({})", quote_identifier(table));
    let rows = toasty::sql::query(&statement).exec(tx).await?;
    Ok(rows
        .iter()
        .filter_map(|row| row.as_record())
        .filter_map(|record| record.fields.get(1))
        .filter_map(value_as_string)
        .collect())
}

pub(super) fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

pub(super) async fn rename_table_if_needed(
    tx: &mut toasty::Transaction<'_>,
    legacy: &str,
    current: &str,
) -> toasty::Result<()> {
    if table_exists(tx, legacy).await? {
        execute(tx, &format!("ALTER TABLE {legacy} RENAME TO {current}")).await?;
    }
    Ok(())
}

pub(super) async fn column_exists(
    tx: &mut toasty::Transaction<'_>,
    table: &str,
    column: &str,
) -> toasty::Result<bool> {
    Ok(table_columns(tx, table)
        .await?
        .iter()
        .any(|name| name == column))
}

pub(super) async fn table_exists(
    tx: &mut toasty::Transaction<'_>,
    name: &str,
) -> toasty::Result<bool> {
    let statement =
        format!("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '{name}'");
    let rows = toasty::sql::query(&statement).exec(tx).await?;
    let count = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(count > 0)
}

pub(super) async fn execute(
    tx: &mut toasty::Transaction<'_>,
    statement: &str,
) -> toasty::Result<()> {
    toasty::sql::query(statement).exec(tx).await?;
    Ok(())
}

pub(super) fn value_as_string(value: &toasty::stmt::Value) -> Option<String> {
    match value {
        toasty::stmt::Value::String(value) => Some(value.clone()),
        _ => None,
    }
}

pub(super) fn value_as_i64(value: &toasty::stmt::Value) -> Option<i64> {
    match value {
        toasty::stmt::Value::I8(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I16(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I32(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I64(v) => Some(*v),
        toasty::stmt::Value::U8(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U16(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U32(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U64(v) => i64::try_from(*v).ok(),
        _ => None,
    }
}
