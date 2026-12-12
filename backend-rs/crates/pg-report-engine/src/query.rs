//! The read-only SQL compiler.
//!
//! Port of `core-back/lib/reportEngineSdk/compiler/QueryAstToSqlCompiler.ts`. The compiler turns a
//! [`DatasetSpec`] into exactly one parameterised `SELECT` statement and never interpolates a
//! value: every predicate becomes a `$n` bind, and every identifier is checked against
//! `^[a-zA-Z_][a-zA-Z0-9_]*$` and double-quoted ([`crate::sql::quote_ident`]).
//!
//! Behaviour that must stay identical to the TS compiler:
//! - joins come from the **base model's** relations; a relation may AND several key pairs
//!   (`keyPairs`), and `additional_on` predicates compile before the select list (so bind
//!   numbering follows the same order);
//! - the merchant scope predicate is engine-injected as a top-level `AND` on the base alias and
//!   every joined alias, and the hidden `__scope_merchant_id` column is cast to `text` when the
//!   query aggregates (PostgreSQL has no `max(uuid)`);
//! - `MINOR_TO_MAJOR_DECIMAL` needs a synthetic minor-unit column, `SIGNED_JOURNAL_AMOUNT` needs
//!   the model's `direction` column, and `CASE_WHEN_ENUM` casts numeric `THEN` values to
//!   `numeric`;
//! - window functions are evaluated over the full filtered/grouped result (a wrapping subquery)
//!   and only then ordered/limited; base columns referenced only by window/order clauses are
//!   projected under a private `__w_` alias and never returned;
//! - `LIMIT` is the smallest of the dataset limit, the model's `maxRowsReturned` and the host
//!   `maxRowsPerDataset`.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::authority::{Catalog, CatalogColumn, CatalogModel};
use crate::spec::{DatasetSpec, OrderBy, SelectField};
use crate::sql::{quote_ident, BindValue, CompileError, SqlBind, SqlTypeHint};
use crate::time;

/// `datasets[].limit.default(1000)`.
pub const DEFAULT_DATASET_LIMIT: u32 = 1_000;
/// `datasets[].limit.max(10_000)`.
pub const MAX_DATASET_LIMIT: u32 = 10_000;
/// `host.defaultCurrencyMinorUnitScale` (LYD = 1000 dirhams).
pub const DEFAULT_CURRENCY_MINOR_UNIT_SCALE: u32 = 1_000;
/// `host.globalLimits.maxRowsPerDataset` in the payment-gateway host.
pub const DEFAULT_MAX_ROWS_PER_DATASET: u32 = 10_000;

/// The `CONTEXT` binding default for `ACTOR_USER_ID` when no actor is supplied.
pub const ZERO_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// The engine-injected merchant identity (`options.merchantScope`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MerchantScope {
    /// The authenticated principal's merchant id.
    pub merchant_id: String,
    /// A session user restricted to some applications (`app_scope_ids`).
    pub application_ids: Vec<String>,
}

impl MerchantScope {
    /// A merchant-wide scope.
    #[must_use]
    pub fn new(merchant_id: impl Into<String>) -> Self {
        Self {
            merchant_id: merchant_id.into(),
            application_ids: Vec::new(),
        }
    }

    /// A scope narrowed to the given applications.
    #[must_use]
    pub fn with_applications(
        merchant_id: impl Into<String>,
        application_ids: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            merchant_id: merchant_id.into(),
            application_ids: application_ids.into_iter().map(Into::into).collect(),
        }
    }
}

/// Compiler inputs.
#[derive(Debug, Clone)]
pub struct CompilerOptions<'a> {
    /// `actorContext.userId` for the `ACTOR_USER_ID` context binding.
    pub actor_user_id: Option<&'a str>,
    /// `actorContext.nowUtcIso` (`Date.toISOString()`); the executor passes its execution clock.
    pub now_utc_iso: Option<&'a str>,
    /// `host.defaultCurrency` for the `DEFAULT_CURRENCY` context binding.
    pub default_currency: Option<&'a str>,
    /// `host.defaultCurrencyMinorUnitScale`.
    pub default_currency_minor_unit_scale: u32,
    /// `host.globalLimits.maxRowsPerDataset`.
    pub max_rows_per_dataset: u32,
    /// The engine-injected merchant identity.
    pub merchant_scope: Option<&'a MerchantScope>,
}

impl Default for CompilerOptions<'_> {
    fn default() -> Self {
        Self {
            actor_user_id: None,
            now_utc_iso: None,
            default_currency: None,
            default_currency_minor_unit_scale: DEFAULT_CURRENCY_MINOR_UNIT_SCALE,
            max_rows_per_dataset: DEFAULT_MAX_ROWS_PER_DATASET,
            merchant_scope: None,
        }
    }
}

impl<'a> CompilerOptions<'a> {
    /// Options with no actor context and no merchant scope.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the actor id used by `ACTOR_USER_ID`.
    #[must_use]
    pub fn with_actor(mut self, actor_user_id: &'a str) -> Self {
        self.actor_user_id = Some(actor_user_id);
        self
    }

    /// Sets the execution clock used by `NOW_UTC`/`TODAY_START_UTC` and by `CURRENT_TIMESTAMP`
    /// consumers that need it.
    #[must_use]
    pub fn with_now(mut self, now_utc_iso: &'a str) -> Self {
        self.now_utc_iso = Some(now_utc_iso);
        self
    }

    /// Sets the host default currency.
    #[must_use]
    pub fn with_default_currency(mut self, currency: &'a str) -> Self {
        self.default_currency = Some(currency);
        self
    }

    /// Sets the merchant scope that is injected into every dataset alias.
    #[must_use]
    pub fn with_merchant_scope(mut self, scope: &'a MerchantScope) -> Self {
        self.merchant_scope = Some(scope);
        self
    }

    /// Sets the host row cap.
    #[must_use]
    pub fn with_max_rows(mut self, max_rows: u32) -> Self {
        self.max_rows_per_dataset = max_rows;
        self
    }

    /// Sets the host minor-unit scale.
    #[must_use]
    pub fn with_minor_unit_scale(mut self, scale: u32) -> Self {
        self.default_currency_minor_unit_scale = scale;
        self
    }
}

/// `compileDatasetQueryToSql`'s return value.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledQuery {
    /// The single `SELECT` statement.
    pub sql: String,
    /// Every `$n` bind, in order.
    pub binds: Vec<SqlBind>,
    /// Aliases that received the engine-injected merchant predicate.
    pub scope_aliases: Vec<String>,
}

impl CompiledQuery {
    /// The values only, in bind order (the TS `values` array).
    #[must_use]
    pub fn values(&self) -> Vec<Value> {
        self.binds.iter().map(SqlBind::to_json).collect()
    }
}

/// A `datasets[].having[]` entry.
#[derive(Debug, Clone, PartialEq)]
struct HavingCondition {
    select_alias: String,
    op: String,
    value: Value,
}

/// `A column that stores (or is exposed in) minor units.`
#[must_use]
pub fn is_minor_unit_column(column: &CatalogColumn) -> bool {
    if column.minor_unit_scale.is_some_and(|scale| scale > 1) {
        return true;
    }
    column.name.ends_with("_minor") && matches!(column.type_name(), Some("bigint") | Some("int"))
}

fn hint_for_column(column: &CatalogColumn) -> SqlTypeHint {
    match column.type_name() {
        Some("uuid") => SqlTypeHint::Uuid,
        Some("int" | "bigint") => SqlTypeHint::Integer,
        Some("decimal") => SqlTypeHint::Numeric,
        Some("boolean") => SqlTypeHint::Boolean,
        Some("datetime") => SqlTypeHint::Timestamp,
        Some("date") => SqlTypeHint::Date,
        Some("enum") => column
            .enum_name
            .clone()
            .map_or(SqlTypeHint::Text, SqlTypeHint::Enum),
        _ => SqlTypeHint::Text,
    }
}

/// An explicit cast for an enum-typed bind: the adapter binds text, so PostgreSQL must convert it
/// exactly like it converts an untyped literal (`'LIVE'::"Environment"`). Text/uuid/timestamp/numeric
/// binds are sent as their Rust type and need no cast.
fn type_cast(hint: &SqlTypeHint) -> Result<String, CompileError> {
    match hint {
        SqlTypeHint::Enum(name) => Ok(format!("::{}", quote_ident(name)?)),
        // A literal `"2026-01-01"` is a JS string; PostgreSQL must coerce it to the column's
        // type instead of rejecting `timestamp >= text` (SQLSTATE 42883).
        SqlTypeHint::Timestamp => Ok("::timestamp".to_owned()),
        SqlTypeHint::Date => Ok("::date".to_owned()),
        SqlTypeHint::Uuid => Ok("::uuid".to_owned()),
        SqlTypeHint::Numeric => Ok("::numeric".to_owned()),
        SqlTypeHint::Integer => Ok("::bigint".to_owned()),
        SqlTypeHint::Boolean => Ok("::boolean".to_owned()),
        SqlTypeHint::Text | SqlTypeHint::Auto => Ok(String::new()),
    }
}

fn bind_value_of(value: Value) -> BindValue {
    match value {
        Value::Array(items) => BindValue::Array(items),
        other => BindValue::Scalar(other),
    }
}

/// `datasets[].limit` (default 1000, clamped to 1..=10 000 like the zod schema).
#[must_use]
pub fn dataset_limit(dataset: &DatasetSpec) -> u32 {
    let raw = dataset
        .extra
        .get("limit")
        .and_then(Value::as_u64)
        .or_else(|| {
            dataset
                .extra
                .get("limit")
                .and_then(Value::as_i64)
                .and_then(|value| u64::try_from(value).ok())
        })
        .unwrap_or(u64::from(DEFAULT_DATASET_LIMIT));
    u32::try_from(raw.clamp(1, u64::from(MAX_DATASET_LIMIT))).unwrap_or(DEFAULT_DATASET_LIMIT)
}

fn having_conditions(dataset: &DatasetSpec) -> Result<Vec<HavingCondition>, CompileError> {
    let Some(value) = dataset.extra.get("having") else {
        return Ok(Vec::new());
    };
    let Value::Array(items) = value else {
        return Err(CompileError::new("INVALID_HAVING: expected an array"));
    };
    let mut conditions = Vec::with_capacity(items.len());
    for item in items {
        let object = item
            .as_object()
            .ok_or_else(|| CompileError::new("INVALID_HAVING: expected an object"))?;
        let select_alias = object
            .get("select_alias")
            .and_then(Value::as_str)
            .ok_or_else(|| CompileError::new("INVALID_HAVING: select_alias is required"))?;
        let op = object
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| CompileError::new("INVALID_HAVING: op is required"))?;
        let value = object.get("value").cloned().unwrap_or(Value::Null);
        conditions.push(HavingCondition {
            select_alias: select_alias.to_owned(),
            op: op.to_owned(),
            value,
        });
    }
    Ok(conditions)
}

/// `compileDatasetQueryToSql`.
pub fn compile_dataset_query(
    dataset: &DatasetSpec,
    catalog: &Catalog,
    resolved_inputs: &Map<String, Value>,
    options: &CompilerOptions<'_>,
) -> Result<CompiledQuery, CompileError> {
    let base_model = catalog
        .models
        .get(&dataset.from_model)
        .ok_or_else(|| CompileError::new(format!("UNKNOWN_MODEL: \"{}\"", dataset.from_model)))?;
    let mut compiler = DatasetCompiler {
        dataset,
        catalog,
        inputs: resolved_inputs,
        options,
        alias_models: HashMap::new(),
        binds: Vec::new(),
    };
    compiler
        .alias_models
        .insert(dataset.from_alias.clone(), base_model);

    let join_clauses = compiler.compile_joins(base_model)?;
    let (scope_sql, scope_aliases) = compiler.compile_scope(base_model)?;
    let having = having_conditions(dataset)?;
    let select_aliases: HashMap<&str, &SelectField> = dataset
        .select
        .iter()
        .map(|select| (select.alias.as_str(), select))
        .collect();
    let scope_aggregated = !dataset.group_by.is_empty()
        || !having.is_empty()
        || dataset
            .select
            .iter()
            .any(|select| select.aggregate.is_some());

    let scope_column_sql = match options.merchant_scope {
        Some(_) => {
            let scopable = base_model.merchant_scopable.as_ref().ok_or_else(|| {
                CompileError::new(format!(
                    "MERCHANT_SCOPE_MODEL_NOT_ALLOWED: \"{}\"",
                    base_model.model_name
                ))
            })?;
            let column = base_model
                .columns
                .get(&scopable.merchant_id_column)
                .ok_or_else(|| {
                    CompileError::new(format!(
                        "MERCHANT_SCOPE_COLUMN_MISSING: \"{}\"",
                        dataset.from_alias
                    ))
                })?;
            Some(format!(
                "{}.{}",
                quote_ident(&dataset.from_alias)?,
                quote_ident(column.db_name())?
            ))
        }
        None => None,
    };
    let scope_select_sql = scope_column_sql.as_ref().map(|column_sql| {
        if scope_aggregated {
            format!("MAX(({column_sql})::text) AS \"__scope_merchant_id\"")
        } else {
            format!("{column_sql} AS \"__scope_merchant_id\"")
        }
    });

    let mut select_parts = Vec::with_capacity(dataset.select.len() + 1);
    for select in &dataset.select {
        select_parts.push(compiler.compile_select_field(select)?);
    }
    if let Some(scope) = scope_select_sql.clone() {
        select_parts.push(scope);
    }
    let base_select_sql = select_parts.join(", ");

    let where_clause = match &dataset.where_filter {
        Some(node) => compiler.compile_where_node(node)?,
        None => None,
    };
    let combined_where: Vec<&String> = [where_clause.as_ref(), scope_sql.as_ref()]
        .into_iter()
        .flatten()
        .collect();
    let where_sql = if combined_where.is_empty() {
        String::new()
    } else {
        let parts: Vec<String> = combined_where
            .iter()
            .map(|part| format!("({part})"))
            .collect();
        format!("WHERE {}", parts.join(" AND "))
    };

    let group_by_sql = if dataset.group_by.is_empty() {
        String::new()
    } else {
        let mut parts = Vec::with_capacity(dataset.group_by.len());
        for group in &dataset.group_by {
            let compiled = match select_aliases.get(group.as_str()) {
                Some(select) => {
                    if select.expression.as_deref() == Some("CASE_WHEN_ENUM") {
                        compiler
                            .resolve_column_sql(select.table_alias.as_deref(), &select.column)?
                    } else {
                        compiler.compile_scalar_expr(select)?
                    }
                }
                None => compiler.resolve_column_sql(None, group)?,
            };
            parts.push(compiled);
        }
        format!("GROUP BY {}", parts.join(", "))
    };

    let having_sql = if having.is_empty() {
        String::new()
    } else {
        let mut parts = Vec::with_capacity(having.len());
        for condition in &having {
            let select = select_aliases
                .get(condition.select_alias.as_str())
                .ok_or_else(|| {
                    CompileError::new(format!(
                        "INVALID_HAVING_ALIAS: \"{}\"",
                        condition.select_alias
                    ))
                })?;
            if select.aggregate.is_none() {
                return Err(CompileError::new(format!(
                    "INVALID_HAVING_ALIAS: \"{}\"",
                    condition.select_alias
                )));
            }
            let aggregate_sql = strip_select_alias(&compiler.compile_select_field(select)?);
            let operator = match condition.op.as_str() {
                "gt" => ">",
                "gte" => ">=",
                "lt" => "<",
                "lte" => "<=",
                "eq" => "=",
                "neq" => "<>",
                other => {
                    return Err(CompileError::new(format!(
                        "INVALID_HAVING_OPERATOR: \"{other}\""
                    )))
                }
            };
            let placeholder = compiler.push(
                BindValue::Scalar(condition.value.clone()),
                SqlTypeHint::Numeric,
            );
            parts.push(format!("{aggregate_sql} {operator} {placeholder}"));
        }
        format!("HAVING {}", parts.join(" AND "))
    };

    let bounded_limit = dataset_limit(dataset)
        .min(base_model.max_rows_returned.unwrap_or(u32::MAX))
        .min(options.max_rows_per_dataset)
        .max(1);

    let order_by_sql = if dataset.order_by.is_empty() {
        String::new()
    } else {
        let mut parts = Vec::with_capacity(dataset.order_by.len());
        for order in &dataset.order_by {
            parts.push(format!(
                "{} {}",
                compiler.order_column(order, &select_aliases)?,
                order_direction(order)
            ));
        }
        format!("ORDER BY {}", parts.join(", "))
    };

    let from_sql = format!(
        "FROM {} AS {}",
        quote_ident(&base_model.table_name)?,
        quote_ident(&dataset.from_alias)?
    );

    // Everything before ORDER BY/LIMIT. The window path reuses the same prefix (with the hidden
    // window/order columns appended to the select list) so WHERE/GROUP BY/HAVING still apply.
    let mut window_base_prefix = vec![
        base_select_sql.clone(),
        from_sql,
        join_clauses.join(" "),
        where_sql,
        group_by_sql,
        having_sql,
    ];
    window_base_prefix.retain(|part| !part.is_empty());
    let mut core_parts = window_base_prefix.clone();
    core_parts.push(order_by_sql);
    core_parts.push(format!("LIMIT {bounded_limit}"));
    core_parts.retain(|part| !part.is_empty());
    let core_sql = core_parts.join(" ");

    if dataset.window_fields.is_empty() {
        return Ok(CompiledQuery {
            sql: format!("SELECT {core_sql}"),
            binds: compiler.binds,
            scope_aliases,
        });
    }

    let mut window_extra_fields: Vec<&str> = Vec::new();
    if !dataset.window_fields.is_empty() {
        for window in &dataset.window_fields {
            let mut fields: Vec<&str> = vec![window.target_field.as_str()];
            fields.extend(window.partition_by.iter().map(String::as_str));
            fields.extend(window.order_by.iter().map(|order| order.field.as_str()));
            for field in fields {
                if !select_aliases.contains_key(field)
                    && base_model.columns.contains_key(field)
                    && !window_extra_fields.contains(&field)
                {
                    window_extra_fields.push(field);
                }
            }
        }
        for order in &dataset.order_by {
            let field = order.field.as_str();
            if !select_aliases.contains_key(field)
                && base_model.columns.contains_key(field)
                && !window_extra_fields.contains(&field)
            {
                window_extra_fields.push(field);
            }
        }
    }
    let hidden_alias = |field: &str| format!("__w_{field}");
    let mut window_extra_select = Vec::with_capacity(window_extra_fields.len());
    for field in &window_extra_fields {
        window_extra_select.push(format!(
            "{} AS {}",
            compiler.resolve_column_sql(None, field)?,
            quote_ident(&hidden_alias(field))?
        ));
    }
    let extra_select_sql = if window_extra_select.is_empty() {
        String::new()
    } else {
        format!(", {}", window_extra_select.join(", "))
    };

    let window_aliases: Vec<&str> = dataset
        .window_fields
        .iter()
        .map(|window| window.alias.as_str())
        .collect();
    let window_order_sql = if dataset.order_by.is_empty() {
        String::new()
    } else {
        let mut parts = Vec::with_capacity(dataset.order_by.len());
        for order in &dataset.order_by {
            let column = if window_aliases.contains(&order.field.as_str()) {
                quote_ident(&order.field)?
            } else {
                window_ref(&order.field, &select_aliases, &hidden_alias)?
            };
            parts.push(format!("{column} {}", order_direction(order)));
        }
        format!("ORDER BY {}", parts.join(", "))
    };

    let mut window_selects = Vec::with_capacity(dataset.window_fields.len());
    for window in &dataset.window_fields {
        let partition_sql = if window.partition_by.is_empty() {
            String::new()
        } else {
            let mut refs = Vec::with_capacity(window.partition_by.len());
            for field in &window.partition_by {
                refs.push(window_ref(field, &select_aliases, &hidden_alias)?);
            }
            format!("PARTITION BY {}", refs.join(", "))
        };
        let order_sql = if window.order_by.is_empty() {
            String::new()
        } else {
            let mut refs = Vec::with_capacity(window.order_by.len());
            for order in &window.order_by {
                refs.push(format!(
                    "{} {}",
                    window_ref(&order.field, &select_aliases, &hidden_alias)?,
                    order_direction(order)
                ));
            }
            format!("ORDER BY {}", refs.join(", "))
        };
        let over_parts: Vec<&str> = [partition_sql.as_str(), order_sql.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        let over_clause = format!("OVER ({})", over_parts.join(" "));
        let target = window_ref(&window.target_field, &select_aliases, &hidden_alias)?;
        let function = window.window_fn.as_deref().unwrap_or("RUNNING_SUM");
        let compiled = match function {
            "RUNNING_SUM" => format!("SUM({target}) {over_clause}"),
            "ROW_NUMBER" => format!("ROW_NUMBER() {over_clause}"),
            "RANK" => format!("RANK() {over_clause}"),
            "PERCENT_OF_TOTAL" => format!(
                "ROUND(({target}::numeric * 100.0) / NULLIF(SUM({target}) OVER ({partition_sql}), 0), 2)"
            ),
            other => {
                return Err(CompileError::new(format!(
                    "INVALID_WINDOW_FUNCTION: \"{other}\""
                )))
            }
        };
        window_selects.push(format!("{compiled} AS {}", quote_ident(&window.alias)?));
    }

    let mut outer_parts = Vec::with_capacity(dataset.select.len() + window_selects.len() + 1);
    for select in &dataset.select {
        outer_parts.push(format!("\"_base\".{}", quote_ident(select.alias.as_str())?));
    }
    if scope_select_sql.is_some() {
        outer_parts.push("\"_base\".\"__scope_merchant_id\"".to_owned());
    }
    outer_parts.extend(window_selects);
    let outer_select_sql = outer_parts.join(", ");

    let window_base_actual = window_base_prefix
        .iter()
        .enumerate()
        .map(|(index, part)| {
            if index == 0 {
                format!("SELECT {part}{extra_select_sql}")
            } else {
                part.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let order_suffix = if window_order_sql.is_empty() {
        String::new()
    } else {
        format!(" {window_order_sql}")
    };

    Ok(CompiledQuery {
        sql: format!(
            "SELECT {outer_select_sql} FROM ({window_base_actual}) AS \"_base\"{order_suffix} LIMIT {bounded_limit}"
        ),
        binds: compiler.binds,
        scope_aliases,
    })
}

fn window_ref(
    field: &str,
    select_aliases: &HashMap<&str, &SelectField>,
    hidden_alias: &impl Fn(&str) -> String,
) -> Result<String, CompileError> {
    let column = if select_aliases.contains_key(field) {
        quote_ident(field)?
    } else {
        quote_ident(&hidden_alias(field))?
    };
    Ok(format!("\"_base\".{column}"))
}

fn order_direction(order: &OrderBy) -> &'static str {
    match order.direction.as_deref() {
        Some("DESC") => "DESC",
        _ => "ASC",
    }
}

/// `compileSelectField(sel).replace(/\s+AS\s+"[^"]+"$/, "")`.
fn strip_select_alias(sql: &str) -> String {
    if !sql.ends_with('"') {
        return sql.to_owned();
    }
    match sql.rfind(" AS \"") {
        Some(index) => sql.get(..index).unwrap_or(sql).to_owned(),
        None => sql.to_owned(),
    }
}

struct DatasetCompiler<'a> {
    dataset: &'a DatasetSpec,
    catalog: &'a Catalog,
    inputs: &'a Map<String, Value>,
    options: &'a CompilerOptions<'a>,
    alias_models: HashMap<String, &'a CatalogModel>,
    binds: Vec<SqlBind>,
}

impl<'a> DatasetCompiler<'a> {
    fn push(&mut self, value: BindValue, hint: SqlTypeHint) -> String {
        self.binds.push(SqlBind { value, hint });
        format!("${}", self.binds.len())
    }

    fn compile_joins(&mut self, base_model: &'a CatalogModel) -> Result<Vec<String>, CompileError> {
        // Clone the join list: `additional_on` compiles through `&mut self`, so the loop must not
        // hold a borrow of `self.dataset` while it pushes binds.
        let joins = self.dataset.joins.clone();
        let from_alias = self.dataset.from_alias.clone();
        let mut join_clauses = Vec::with_capacity(joins.len());
        for join in &joins {
            let relation_name = join.relation_name.clone().unwrap_or_default();
            let Some(relation) = base_model.relations.get(&relation_name) else {
                return Err(CompileError::new(format!(
                    "INVALID_JOIN_RELATION: \"{relation_name}\" -> \"{}\"",
                    join.target_model
                )));
            };
            let Some(target_model) = self.catalog.models.get(&join.target_model) else {
                return Err(CompileError::new(format!(
                    "INVALID_JOIN_RELATION: \"{relation_name}\" -> \"{}\"",
                    join.target_model
                )));
            };
            if relation.target_model != join.target_model {
                return Err(CompileError::new(format!(
                    "INVALID_JOIN_RELATION: \"{relation_name}\" -> \"{}\"",
                    join.target_model
                )));
            }
            self.alias_models.insert(join.alias.clone(), target_model);

            let mut conditions = Vec::new();
            for pair in relation.effective_key_pairs() {
                let source_column = base_model.columns.get(&pair.source_key).map_or_else(
                    || pair.source_key.clone(),
                    |column| column.db_name().to_owned(),
                );
                let target_column = target_model.columns.get(&pair.target_key).map_or_else(
                    || pair.target_key.clone(),
                    |column| column.db_name().to_owned(),
                );
                conditions.push(format!(
                    "{}.{} = {}.{}",
                    quote_ident(&from_alias)?,
                    quote_ident(&source_column)?,
                    quote_ident(&join.alias)?,
                    quote_ident(&target_column)?
                ));
            }
            let mut on_sql = conditions.join(" AND ");
            if let Some(additional) = &join.additional_on {
                if let Some(extra) = self.compile_where_node(additional)? {
                    on_sql = format!("({on_sql}) AND ({extra})");
                }
            }
            let join_type = match join.join_type.as_deref() {
                Some("LEFT") => "LEFT",
                _ => "INNER",
            };
            join_clauses.push(format!(
                "{join_type} JOIN {} AS {} ON {on_sql}",
                quote_ident(&target_model.table_name)?,
                quote_ident(&join.alias)?
            ));
        }
        Ok(join_clauses)
    }

    fn compile_scope(
        &mut self,
        base_model: &'a CatalogModel,
    ) -> Result<(Option<String>, Vec<String>), CompileError> {
        let Some(scope) = self.options.merchant_scope else {
            return Ok((None, Vec::new()));
        };
        // Owned aliases: the loop below pushes binds through `&mut self`.
        let mut entries: Vec<(String, Option<&'a CatalogModel>)> =
            vec![(self.dataset.from_alias.clone(), Some(base_model))];
        for join in &self.dataset.joins {
            entries.push((
                join.alias.clone(),
                self.catalog.models.get(&join.target_model),
            ));
        }
        let mut conditions = Vec::with_capacity(entries.len());
        let mut scope_aliases = Vec::with_capacity(entries.len());
        for (alias, model) in entries {
            let Some(model) = model else {
                return Err(CompileError::new(format!(
                    "MERCHANT_SCOPE_MODEL_NOT_ALLOWED: \"{alias}\""
                )));
            };
            let Some(scopable) = model.merchant_scopable.as_ref() else {
                return Err(CompileError::new(format!(
                    "MERCHANT_SCOPE_MODEL_NOT_ALLOWED: \"{}\"",
                    model.model_name
                )));
            };
            let Some(column) = model.columns.get(&scopable.merchant_id_column) else {
                return Err(CompileError::new(format!(
                    "MERCHANT_SCOPE_COLUMN_MISSING: \"{alias}\""
                )));
            };
            let placeholder = self.push(
                BindValue::Scalar(Value::String(scope.merchant_id.clone())),
                if column.type_name() == Some("uuid") {
                    SqlTypeHint::Uuid
                } else {
                    hint_for_column(column)
                },
            );
            conditions.push(format!(
                "{}.{} = {placeholder}",
                quote_ident(&alias)?,
                quote_ident(column.db_name())?
            ));
            if !scope.application_ids.is_empty() {
                let Some(application_column_name) = scopable.application_id_column.as_ref() else {
                    return Err(CompileError::new(format!(
                        "APP_SCOPE_MODEL_NOT_ALLOWED: \"{}\"",
                        model.model_name
                    )));
                };
                let Some(application_column) = model.columns.get(application_column_name) else {
                    return Err(CompileError::new(format!(
                        "APP_SCOPE_MODEL_NOT_ALLOWED: \"{}\"",
                        model.model_name
                    )));
                };
                let array: Vec<Value> = scope
                    .application_ids
                    .iter()
                    .map(|id| Value::String(id.clone()))
                    .collect();
                let placeholder = self.push(BindValue::Array(array), SqlTypeHint::Uuid);
                conditions.push(format!(
                    "{}.{} = ANY({placeholder}::uuid[])",
                    quote_ident(&alias)?,
                    quote_ident(application_column.db_name())?
                ));
            }
            scope_aliases.push(alias);
        }
        Ok((Some(conditions.join(" AND ")), scope_aliases))
    }

    fn model_for(&self, alias: Option<&str>) -> Result<&'a CatalogModel, CompileError> {
        let alias = alias.unwrap_or(&self.dataset.from_alias);
        self.alias_models
            .get(alias)
            .copied()
            .ok_or_else(|| CompileError::new(format!("UNKNOWN_TABLE_ALIAS: \"{alias}\"")))
    }

    fn column_for(
        &self,
        alias: Option<&str>,
        column_name: &str,
    ) -> Result<(&'a CatalogColumn, String), CompileError> {
        let alias = alias.unwrap_or(&self.dataset.from_alias);
        let model = self.model_for(Some(alias))?;
        let column = model.columns.get(column_name).ok_or_else(|| {
            CompileError::new(format!("UNKNOWN_COLUMN: \"{alias}.{column_name}\""))
        })?;
        if column.sensitivity == crate::authority::Sensitivity::ForbiddenSecret {
            return Err(CompileError::new(format!(
                "FORBIDDEN_SECRET_COLUMN: \"{alias}.{column_name}\""
            )));
        }
        Ok((column, alias.to_owned()))
    }

    fn resolve_column_sql(
        &self,
        alias: Option<&str>,
        column_name: &str,
    ) -> Result<String, CompileError> {
        let (column, alias) = self.column_for(alias, column_name)?;
        let raw = format!(
            "{}.{}",
            quote_ident(&alias)?,
            quote_ident(column.db_name())?
        );
        match column.minor_unit_scale {
            Some(scale) if scale != 1 => Ok(format!("ROUND(({raw}::numeric * {scale}))")),
            _ => Ok(raw),
        }
    }

    fn compile_scalar_expr(&mut self, select: &SelectField) -> Result<String, CompileError> {
        let column_sql = self.resolve_column_sql(select.table_alias.as_deref(), &select.column)?;
        let expression = select.expression.as_deref().unwrap_or("COLUMN");
        match expression {
            "COLUMN" => Ok(column_sql),
            "COALESCE_ZERO" => Ok(format!("COALESCE({column_sql}, 0)")),
            "DATE_TRUNC_HOUR" => Ok(format!("date_trunc('hour', {column_sql})")),
            "DATE_TRUNC_DAY" => Ok(format!("date_trunc('day', {column_sql})")),
            "DATE_TRUNC_WEEK" => Ok(format!("date_trunc('week', {column_sql})")),
            "DATE_TRUNC_MONTH" => Ok(format!("date_trunc('month', {column_sql})")),
            "MINOR_TO_MAJOR_DECIMAL" => {
                let (column, _) = self.column_for(select.table_alias.as_deref(), &select.column)?;
                if !is_minor_unit_column(column) {
                    return Err(CompileError::new(format!(
                        "MINOR_TO_MAJOR_REQUIRES_MINOR_COLUMN: \"{}\"",
                        select.column
                    )));
                }
                let scale = column
                    .minor_unit_scale
                    .unwrap_or(self.options.default_currency_minor_unit_scale)
                    .max(1);
                Ok(format!("ROUND(({column_sql}::numeric / {scale}.0), 3)"))
            }
            "SIGNED_JOURNAL_AMOUNT" => {
                let direction_sql =
                    self.resolve_column_sql(select.table_alias.as_deref(), "direction")?;
                Ok(format!(
                    "CASE WHEN {direction_sql} = 'DEBIT' THEN {column_sql} ELSE -({column_sql}) END"
                ))
            }
            "AGE_DAYS" => Ok(format!(
                "(EXTRACT(EPOCH FROM (CURRENT_TIMESTAMP - {column_sql})) / 86400.0)"
            )),
            "CASE_WHEN_ENUM" => {
                let Some(Value::Object(case_map)) = select.extra.get("case_map") else {
                    return Ok(column_sql);
                };
                if case_map.is_empty() {
                    return Ok(column_sql);
                }
                let (field_column, _) =
                    self.column_for(select.table_alias.as_deref(), &select.column)?;
                let key_cast = type_cast(&hint_for_column(field_column))?;
                let mut branches = Vec::with_capacity(case_map.len());
                for (key, value) in case_map {
                    let numeric = matches!(value, Value::Number(_));
                    let placeholder = self.push(
                        BindValue::Scalar(value.clone()),
                        if numeric {
                            SqlTypeHint::Numeric
                        } else {
                            SqlTypeHint::Text
                        },
                    );
                    let typed = if numeric {
                        format!("{placeholder}::numeric")
                    } else {
                        placeholder
                    };
                    let key_placeholder = self.push(
                        BindValue::Scalar(Value::String(key.clone())),
                        SqlTypeHint::Text,
                    );
                    branches.push(format!(
                        "WHEN {column_sql} = {key_placeholder}{key_cast} THEN {typed}"
                    ));
                }
                Ok(format!("CASE {} ELSE NULL END", branches.join(" ")))
            }
            other => Err(CompileError::new(format!(
                "INVALID_SCALAR_EXPRESSION: \"{other}\""
            ))),
        }
    }

    fn compile_select_field(&mut self, select: &SelectField) -> Result<String, CompileError> {
        let alias_sql = quote_ident(&select.alias)?;
        if select.column == "*" && select.aggregate.as_deref() == Some("COUNT") {
            return Ok(format!("COUNT(*)::bigint AS {alias_sql}"));
        }
        let inner = self.compile_scalar_expr(select)?;
        let Some(aggregate) = select.aggregate.as_deref() else {
            return Ok(format!("{inner} AS {alias_sql}"));
        };
        match aggregate {
            "COUNT" => Ok(format!("COUNT({inner})::bigint AS {alias_sql}")),
            "COUNT_DISTINCT" => Ok(format!("COUNT(DISTINCT {inner})::bigint AS {alias_sql}")),
            "SUM" => Ok(format!("COALESCE(SUM({inner}), 0) AS {alias_sql}")),
            "AVG" => Ok(format!("COALESCE(AVG({inner}), 0) AS {alias_sql}")),
            "MIN" => Ok(format!("MIN({inner}) AS {alias_sql}")),
            "MAX" => Ok(format!("MAX({inner}) AS {alias_sql}")),
            "SUM_DEBIT_MINOR" => {
                let direction_sql =
                    self.resolve_column_sql(select.table_alias.as_deref(), "direction")?;
                Ok(format!(
                    "COALESCE(SUM(CASE WHEN {direction_sql} = 'DEBIT' THEN {inner} ELSE 0 END), 0) AS {alias_sql}"
                ))
            }
            "SUM_CREDIT_MINOR" => {
                let direction_sql =
                    self.resolve_column_sql(select.table_alias.as_deref(), "direction")?;
                Ok(format!(
                    "COALESCE(SUM(CASE WHEN {direction_sql} = 'CREDIT' THEN {inner} ELSE 0 END), 0) AS {alias_sql}"
                ))
            }
            other => Err(CompileError::new(format!("INVALID_AGGREGATE: \"{other}\""))),
        }
    }

    fn order_column(
        &self,
        order: &OrderBy,
        select_aliases: &HashMap<&str, &SelectField>,
    ) -> Result<String, CompileError> {
        if select_aliases.contains_key(order.field.as_str()) {
            return quote_ident(&order.field);
        }
        self.resolve_column_sql(None, &order.field)
    }

    fn resolve_binding(
        &self,
        binding: &Value,
    ) -> Result<Option<(BindValue, SqlTypeHint)>, CompileError> {
        let Some(object) = binding.as_object() else {
            return Err(CompileError::new("INVALID_WHERE_BINDING"));
        };
        let source = object.get("source").and_then(Value::as_str).unwrap_or("");
        match source {
            "LITERAL" => {
                let value = object.get("value").cloned().unwrap_or(Value::Null);
                Ok(Some((bind_value_of(value), SqlTypeHint::Auto)))
            }
            "CONTEXT" => {
                let key = object
                    .get("context_key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CompileError::new("INVALID_CONTEXT_KEY"))?;
                let now_iso = self.options.now_utc_iso.map_or_else(
                    || time::iso_from_epoch_ms(time::now_epoch_ms()),
                    str::to_owned,
                );
                let resolved = match key {
                    "ACTOR_USER_ID" => (
                        Value::String(self.options.actor_user_id.unwrap_or(ZERO_UUID).to_owned()),
                        SqlTypeHint::Uuid,
                    ),
                    "NOW_UTC" => (Value::String(now_iso), SqlTypeHint::Timestamp),
                    "TODAY_START_UTC" => (
                        Value::String(format!(
                            "{}T00:00:00.000Z",
                            now_iso.get(..10).unwrap_or(&now_iso)
                        )),
                        SqlTypeHint::Timestamp,
                    ),
                    "DEFAULT_CURRENCY" => {
                        let currency = self
                            .options
                            .default_currency
                            .ok_or_else(|| CompileError::new("MISSING_DEFAULT_CURRENCY"))?;
                        (Value::String(currency.to_owned()), SqlTypeHint::Text)
                    }
                    other => {
                        return Err(CompileError::new(format!(
                            "INVALID_CONTEXT_KEY: \"{other}\""
                        )))
                    }
                };
                Ok(Some((BindValue::Scalar(resolved.0), resolved.1)))
            }
            _ => {
                let input_key = object
                    .get("input_key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CompileError::new("MISSING_REQUIRED_INPUT_BINDING"))?;
                let omit_if_empty = object
                    .get("omit_if_empty")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let raw = self.inputs.get(input_key);
                if raw.is_none_or(|value| {
                    value.is_null() || matches!(value, Value::String(text) if text.is_empty())
                }) {
                    if omit_if_empty {
                        return Ok(None);
                    }
                    return Err(CompileError::new(format!(
                        "MISSING_REQUIRED_INPUT_BINDING: \"{input_key}\""
                    )));
                }
                let raw = raw.cloned().unwrap_or(Value::Null);
                let range_bound = object.get("range_bound").and_then(Value::as_str);
                if let (Some(bound), Some(range)) = (range_bound, raw.as_object()) {
                    if range.contains_key("start") && range.contains_key("end") {
                        let start = range.get("start").cloned().unwrap_or(Value::Null);
                        let end = range.get("end").cloned().unwrap_or(Value::Null);
                        return Ok(Some(match bound {
                            "START" => (BindValue::Scalar(start), SqlTypeHint::Timestamp),
                            "END" => (BindValue::Scalar(end), SqlTypeHint::Timestamp),
                            _ => (BindValue::Array(vec![start, end]), SqlTypeHint::Timestamp),
                        }));
                    }
                }
                Ok(Some((bind_value_of(raw), SqlTypeHint::Auto)))
            }
        }
    }

    fn compile_where_node(&mut self, node: &Value) -> Result<Option<String>, CompileError> {
        let Some(object) = node.as_object() else {
            return Err(CompileError::new("INVALID_WHERE_NODE"));
        };
        if object.get("kind").and_then(Value::as_str) == Some("GROUP") {
            let logic = match object.get("logic").and_then(Value::as_str) {
                Some("OR") => "OR",
                _ => "AND",
            };
            let Some(Value::Array(conditions)) = object.get("conditions") else {
                return Ok(None);
            };
            let mut compiled = Vec::with_capacity(conditions.len());
            for condition in conditions {
                if let Some(sql) = self.compile_where_node(condition)? {
                    compiled.push(format!("({sql})"));
                }
            }
            if compiled.is_empty() {
                return Ok(None);
            }
            return Ok(Some(compiled.join(&format!(" {logic} "))));
        }

        let column = object
            .get("column")
            .and_then(Value::as_str)
            .ok_or_else(|| CompileError::new("INVALID_WHERE_NODE: column is required"))?;
        let alias = object.get("table_alias").and_then(Value::as_str);
        let (catalog_column, _) = self.column_for(alias, column)?;
        let hint = hint_for_column(catalog_column);
        let cast = type_cast(&hint)?;
        let column_sql = self.resolve_column_sql(alias, column)?;
        let op = object
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| CompileError::new("INVALID_WHERE_NODE: op is required"))?;
        if op == "is_null" {
            return Ok(Some(format!("{column_sql} IS NULL")));
        }
        if op == "is_not_null" {
            return Ok(Some(format!("{column_sql} IS NOT NULL")));
        }
        let Some(binding) = object.get("binding") else {
            return Err(CompileError::new(format!(
                "MISSING_WHERE_BINDING: \"{column}\" ({op})"
            )));
        };
        let Some((value, _)) = self.resolve_binding(binding)? else {
            return Ok(None);
        };

        let comparison = |compiler: &mut Self, operator: &str| match &value {
            BindValue::Array(_) => Err(CompileError::new(format!(
                "WHERE_VALUE_MUST_BE_SCALAR: \"{column}\" ({op})"
            ))),
            BindValue::Scalar(scalar) => {
                let placeholder = compiler.push(BindValue::Scalar(scalar.clone()), hint.clone());
                Ok(Some(format!("{column_sql} {operator} {placeholder}{cast}")))
            }
        };

        match op {
            "eq" => comparison(self, "="),
            "neq" => comparison(self, "<>"),
            "gt" => comparison(self, ">"),
            "gte" => comparison(self, ">="),
            "lt" => comparison(self, "<"),
            "lte" => comparison(self, "<="),
            "ilike_prefix" => {
                let text = value.to_json();
                let pattern = format!(
                    "{}%",
                    crate::sql::escape_like_pattern(&crate::sql::js_string_of(&text))
                );
                let placeholder =
                    self.push(BindValue::Scalar(Value::String(pattern)), SqlTypeHint::Text);
                Ok(Some(format!(
                    "{column_sql} ILIKE {placeholder} ESCAPE '\\'"
                )))
            }
            "between" => {
                let pair = match &value {
                    BindValue::Array(items) if items.len() == 2 => {
                        Some((items[0].clone(), items[1].clone()))
                    }
                    BindValue::Scalar(Value::Object(range))
                        if range.contains_key("start") && range.contains_key("end") =>
                    {
                        Some((
                            range.get("start").cloned().unwrap_or(Value::Null),
                            range.get("end").cloned().unwrap_or(Value::Null),
                        ))
                    }
                    _ => None,
                };
                let Some((start, end)) = pair else {
                    return Err(CompileError::new(format!(
                        "BETWEEN_REQUIRES_RANGE_PAIR: \"{column}\""
                    )));
                };
                let start_placeholder = self.push(BindValue::Scalar(start), hint.clone());
                let end_placeholder = self.push(BindValue::Scalar(end), hint.clone());
                Ok(Some(format!(
                    "{column_sql} BETWEEN {start_placeholder}{cast} AND {end_placeholder}{cast}"
                )))
            }
            "in" | "not_in" => {
                let items = match &value {
                    BindValue::Array(items) => items.clone(),
                    BindValue::Scalar(scalar) => vec![scalar.clone()],
                };
                if items.is_empty() {
                    return Ok(Some(if op == "in" { "1 = 0" } else { "1 = 1" }.to_owned()));
                }
                let mut placeholders = Vec::with_capacity(items.len());
                for item in items {
                    placeholders.push(self.push(BindValue::Scalar(item), hint.clone()));
                }
                let placeholders: Vec<String> = placeholders
                    .into_iter()
                    .map(|placeholder| format!("{placeholder}{cast}"))
                    .collect();
                let keyword = if op == "in" { "IN" } else { "NOT IN" };
                Ok(Some(format!(
                    "{column_sql} {keyword} ({})",
                    placeholders.join(", ")
                )))
            }
            other => Err(CompileError::new(format!(
                "INVALID_WHERE_OPERATOR: \"{other}\""
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{
        Catalog, CatalogColumn, CatalogModel, CatalogRelation, Domain, MerchantScopable,
        Sensitivity,
    };
    use crate::spec::DatasetSpec;
    use serde_json::json;

    fn column(name: &str, column_type: &str, sensitivity: Sensitivity) -> CatalogColumn {
        CatalogColumn::new(name, sensitivity).with_type(column_type)
    }

    fn attempt_model() -> CatalogModel {
        CatalogModel::new("payment_attempts", "payment_attempts", Domain::Payments)
            .with_merchant_scope(MerchantScopable::new("merchant_id"))
            .with_max_rows_returned(5_000)
            .with_column(column("id", "uuid", Sensitivity::Internal))
            .with_column(column("merchant_id", "uuid", Sensitivity::Internal))
            .with_column(column("application_id", "uuid", Sensitivity::Internal))
            .with_column(column("status", "enum", Sensitivity::Public).with_enum("AttemptStatus"))
            .with_column(column("currency", "string", Sensitivity::Public))
            .with_column(
                column("direction", "enum", Sensitivity::Public).with_enum("JournalDirection"),
            )
            .with_column(
                column("amount_minor", "bigint", Sensitivity::Internal)
                    .with_minor_unit_scale(1_000),
            )
            .with_column(column("created_at", "datetime", Sensitivity::Public))
            .with_column(
                column("email", "string", Sensitivity::PiiMasked).with_redaction("MASK_MIDDLE"),
            )
            .with_relation(CatalogRelation::new(
                "merchant",
                "merchants",
                "merchant_id",
                "id",
            ))
    }

    fn merchant_model() -> CatalogModel {
        CatalogModel::new("merchants", "merchants", Domain::Merchants)
            .with_merchant_scope(MerchantScopable::new("id"))
            .with_column(column("id", "uuid", Sensitivity::Internal))
            .with_column(column("trade_name", "string", Sensitivity::Internal))
            .with_column(column("status", "enum", Sensitivity::Public))
    }

    fn catalog() -> Catalog {
        Catalog::new()
            .with_model(attempt_model())
            .with_model(merchant_model())
    }

    fn dataset(raw: Value) -> DatasetSpec {
        serde_json::from_value(raw).expect("dataset fixture")
    }

    #[test]
    fn aggregates_group_by_and_limit_match_the_ts_shape() {
        let ds = dataset(json!({
            "dataset_id": "totals",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [
                {"alias": "currency", "column": "currency"},
                {"alias": "total", "column": "amount_minor", "aggregate": "SUM"},
                {"alias": "count", "column": "id", "aggregate": "COUNT"}
            ],
            "group_by": ["currency"],
            "order_by": [{"field": "total", "direction": "DESC"}],
            "limit": 10
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled.sql.starts_with("SELECT "));
        assert!(compiled.sql.contains(
            "COALESCE(SUM(ROUND((\"pa\".\"amount_minor\"::numeric * 1000))), 0) AS \"total\""
        ));
        assert!(compiled
            .sql
            .contains("COUNT(\"pa\".\"id\")::bigint AS \"count\""));
        assert!(compiled.sql.contains("FROM \"payment_attempts\" AS \"pa\""));
        assert!(compiled.sql.contains("GROUP BY \"pa\".\"currency\""));
        assert!(compiled.sql.contains("ORDER BY \"total\" DESC"));
        assert!(compiled.sql.contains("LIMIT 10"));
    }

    #[test]
    fn limit_is_the_minimum_of_dataset_model_and_host() {
        let mut raw = json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}]
        });
        assert_eq!(dataset_limit(&dataset(raw.clone())), 1_000);
        let compiled = compile_dataset_query(
            &dataset(raw.clone()),
            &catalog(),
            &Map::new(),
            &CompilerOptions::new(),
        )
        .expect("compiles");
        assert!(compiled.sql.contains("LIMIT 1000"));

        raw["limit"] = json!(9_000);
        let compiled = compile_dataset_query(
            &dataset(raw.clone()),
            &catalog(),
            &Map::new(),
            &CompilerOptions::new(),
        )
        .expect("compiles");
        assert!(compiled.sql.contains("LIMIT 5000"), "model cap 5000 wins");

        raw["limit"] = json!(10);
        let options = CompilerOptions::new().with_max_rows(7);
        let compiled = compile_dataset_query(&dataset(raw), &catalog(), &Map::new(), &options)
            .expect("compiles");
        assert!(compiled.sql.contains("LIMIT 7"), "host cap wins");
    }

    #[test]
    fn where_tree_binds_in_the_ts_order_and_escapes_like() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}],
            "where": {
                "kind": "GROUP",
                "logic": "AND",
                "conditions": [
                    {"kind": "PREDICATE", "column": "merchant_id", "op": "eq",
                     "binding": {"source": "INPUT", "input_key": "merchantId"}},
                    {"kind": "GROUP", "logic": "OR", "conditions": [
                        {"kind": "PREDICATE", "column": "currency", "op": "in",
                         "binding": {"source": "INPUT", "input_key": "currencies"}},
                        {"kind": "PREDICATE", "column": "email", "op": "ilike_prefix",
                         "binding": {"source": "INPUT", "input_key": "emailPrefix"}},
                        {"kind": "PREDICATE", "column": "status", "op": "is_null"}
                    ]}
                ]
            }
        }));
        let inputs = json!({
            "merchantId": "11111111-1111-4111-8111-111111111111",
            "currencies": ["LYD", "USD"],
            "emailPrefix": "50%_"
        });
        let compiled = compile_dataset_query(
            &ds,
            &catalog(),
            inputs.as_object().expect("object"),
            &CompilerOptions::new(),
        )
        .expect("compiles");
        let values = compiled.values();
        assert_eq!(values.len(), 4);
        assert_eq!(values[0], json!("11111111-1111-4111-8111-111111111111"));
        assert_eq!(values[1], json!("LYD"));
        assert_eq!(values[2], json!("USD"));
        assert_eq!(values[3], json!("50\\%\\_%"));
        assert!(compiled.sql.contains("(\"pa\".\"currency\" IN ($2, $3))"));
        assert!(compiled
            .sql
            .contains("(\"pa\".\"email\" ILIKE $4 ESCAPE '\\')"));
        assert!(compiled.sql.contains("(\"pa\".\"status\" IS NULL)"));
        assert!(compiled
            .sql
            .contains("WHERE ((\"pa\".\"merchant_id\" = $1::uuid) AND ("));
    }

    #[test]
    fn omit_if_empty_skips_the_predicate_and_empty_in_is_false() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}],
            "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                {"kind": "PREDICATE", "column": "currency", "op": "eq",
                 "binding": {"source": "INPUT", "input_key": "currency", "omit_if_empty": true}},
                {"kind": "PREDICATE", "column": "status", "op": "in",
                 "binding": {"source": "INPUT", "input_key": "statuses"}}
            ]}
        }));
        let inputs = json!({"statuses": []});
        let compiled = compile_dataset_query(
            &ds,
            &catalog(),
            inputs.as_object().expect("object"),
            &CompilerOptions::new(),
        )
        .expect("compiles");
        assert!(compiled.sql.contains("(1 = 0)"));
        assert!(!compiled.sql.contains("\"currency\""));
        assert!(compiled.binds.is_empty());

        let missing = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect_err("missing required input");
        assert_eq!(
            missing.message(),
            "MISSING_REQUIRED_INPUT_BINDING: \"statuses\""
        );
    }

    #[test]
    fn unknown_model_column_and_secret_column_errors_match_ts() {
        let unknown_model = dataset(json!({
            "dataset_id": "d",
            "from_model": "not_a_model",
            "select": [{"alias": "n", "column": "id"}]
        }));
        assert_eq!(
            compile_dataset_query(
                &unknown_model,
                &catalog(),
                &Map::new(),
                &CompilerOptions::new()
            )
            .unwrap_err()
            .message(),
            "UNKNOWN_MODEL: \"not_a_model\""
        );

        let unknown_column = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "nope"}]
        }));
        assert_eq!(
            compile_dataset_query(
                &unknown_column,
                &catalog(),
                &Map::new(),
                &CompilerOptions::new()
            )
            .unwrap_err()
            .message(),
            "UNKNOWN_COLUMN: \"pa.nope\""
        );

        let mut with_secret = catalog();
        let mut model = attempt_model();
        model.columns.insert(
            "entries_ciphertext".to_owned(),
            column("entries_ciphertext", "string", Sensitivity::ForbiddenSecret),
        );
        with_secret.models.insert(model.model_name.clone(), model);
        let secret = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "entries_ciphertext"}]
        }));
        assert_eq!(
            compile_dataset_query(&secret, &with_secret, &Map::new(), &CompilerOptions::new())
                .unwrap_err()
                .message(),
            "FORBIDDEN_SECRET_COLUMN: \"pa.entries_ciphertext\""
        );
    }

    #[test]
    fn joins_use_relations_key_pairs_and_additional_on() {
        let mut catalog = catalog();
        let mut attempts = attempt_model();
        attempts.relations.insert(
            "application".to_owned(),
            CatalogRelation::new("application", "applications", "application_id", "id"),
        );
        catalog
            .models
            .insert("payment_attempts".to_owned(), attempts);
        catalog.models.insert(
            "applications".to_owned(),
            CatalogModel::new("applications", "applications", Domain::Merchants)
                .with_column(column("id", "uuid", Sensitivity::Internal))
                .with_column(column("name", "string", Sensitivity::Internal))
                .with_column(column("environment", "enum", Sensitivity::Public)),
        );
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "joins": [{
                "join_type": "LEFT",
                "relation_name": "application",
                "target_model": "applications",
                "alias": "ap",
                "additional_on": {"kind": "PREDICATE", "table_alias": "ap",
                    "column": "environment", "op": "eq",
                    "binding": {"source": "LITERAL", "value": "LIVE"}}
            }],
            "select": [
                {"alias": "name", "table_alias": "ap", "column": "name"},
                {"alias": "n", "column": "id", "aggregate": "COUNT"}
            ],
            "group_by": ["name"]
        }));
        let compiled = compile_dataset_query(&ds, &catalog, &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled
            .sql
            .contains("LEFT JOIN \"applications\" AS \"ap\" ON (\"pa\".\"application_id\" = \"ap\".\"id\") AND (\"ap\".\"environment\" = $1)"));
        assert_eq!(compiled.values(), vec![json!("LIVE")]);
        assert!(compiled.sql.contains("GROUP BY \"ap\".\"name\""));
    }

    #[test]
    fn composite_join_keys_are_anded() {
        let mut catalog = catalog();
        let mut attempts = attempt_model();
        attempts.relations.insert(
            "composite".to_owned(),
            CatalogRelation {
                name: "composite".to_owned(),
                target_model: "targets".to_owned(),
                cardinality: Some("MANY_TO_ONE".to_owned()),
                source_key: Some("merchant_id".to_owned()),
                target_key: Some("id".to_owned()),
                key_pairs: vec![
                    crate::authority::CatalogKeyPair::new("merchant_id", "merchant_id"),
                    crate::authority::CatalogKeyPair::new("application_id", "application_id"),
                ],
            },
        );
        catalog
            .models
            .insert("payment_attempts".to_owned(), attempts);
        catalog.models.insert(
            "targets".to_owned(),
            CatalogModel::new("targets", "targets", Domain::Operations)
                .with_column(column("merchant_id", "uuid", Sensitivity::Internal))
                .with_column(column("application_id", "uuid", Sensitivity::Internal))
                .with_column(column("id", "uuid", Sensitivity::Internal)),
        );
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "joins": [{"join_type": "INNER", "relation_name": "composite", "target_model": "targets", "alias": "tg"}],
            "select": [{"alias": "id", "table_alias": "tg", "column": "id"}]
        }));
        let compiled = compile_dataset_query(&ds, &catalog, &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled.sql.contains(
            "ON \"t0\".\"merchant_id\" = \"tg\".\"merchant_id\" AND \"t0\".\"application_id\" = \"tg\".\"application_id\""
        ));
    }

    #[test]
    fn invalid_join_relation_is_reported() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "joins": [{"join_type": "INNER", "relation_name": "nope", "target_model": "merchants", "alias": "m"}],
            "select": [{"alias": "id", "column": "id"}]
        }));
        assert_eq!(
            compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
                .unwrap_err()
                .message(),
            "INVALID_JOIN_RELATION: \"nope\" -> \"merchants\""
        );
    }

    #[test]
    fn merchant_scope_is_injected_on_every_alias_and_casts_when_aggregated() {
        let scope = MerchantScope::new("11111111-1111-4111-8111-111111111111");
        let options = CompilerOptions::new().with_merchant_scope(&scope);
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "joins": [{"join_type": "LEFT", "relation_name": "merchant", "target_model": "merchants", "alias": "m"}],
            "select": [
                {"alias": "merchant", "table_alias": "m", "column": "trade_name"},
                {"alias": "total", "column": "amount_minor", "aggregate": "SUM"}
            ],
            "group_by": ["merchant"]
        }));
        let compiled =
            compile_dataset_query(&ds, &catalog(), &Map::new(), &options).expect("compiles");
        assert_eq!(
            compiled.scope_aliases,
            vec!["pa".to_owned(), "m".to_owned()]
        );
        assert!(compiled
            .sql
            .contains("WHERE (\"pa\".\"merchant_id\" = $1 AND \"m\".\"id\" = $2)"));
        assert!(compiled
            .sql
            .contains("MAX((\"pa\".\"merchant_id\")::text) AS \"__scope_merchant_id\""));
        assert_eq!(
            compiled.values(),
            vec![
                json!("11111111-1111-4111-8111-111111111111"),
                json!("11111111-1111-4111-8111-111111111111")
            ]
        );
    }

    #[test]
    fn application_scope_narrows_every_alias_and_requires_the_column() {
        let scope = MerchantScope::with_applications(
            "11111111-1111-4111-8111-111111111111",
            ["22222222-2222-4222-8222-222222222222"],
        );
        let options = CompilerOptions::new().with_merchant_scope(&scope);
        let mut scoped_catalog = catalog();
        let mut attempts = attempt_model();
        attempts.merchant_scopable = Some(MerchantScopable {
            merchant_id_column: "merchant_id".to_owned(),
            application_id_column: Some("application_id".to_owned()),
        });
        scoped_catalog
            .models
            .insert("payment_attempts".to_owned(), attempts);
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}]
        }));
        let compiled =
            compile_dataset_query(&ds, &scoped_catalog, &Map::new(), &options).expect("compiles");
        assert!(compiled
            .sql
            .contains("\"pa\".\"application_id\" = ANY($2::uuid[])"));
        assert_eq!(
            compiled.binds[1].value,
            BindValue::Array(vec![json!("22222222-2222-4222-8222-222222222222")])
        );

        // merchants has no application column: a restricted user cannot report on it.
        let merchants = dataset(json!({
            "dataset_id": "d",
            "from_model": "merchants",
            "select": [{"alias": "id", "column": "id"}]
        }));
        assert_eq!(
            compile_dataset_query(&merchants, &catalog(), &Map::new(), &options)
                .unwrap_err()
                .message(),
            "APP_SCOPE_MODEL_NOT_ALLOWED: \"merchants\""
        );
    }

    #[test]
    fn a_non_scopable_model_is_refused() {
        let mut catalog = catalog();
        catalog.models.insert(
            "users".to_owned(),
            CatalogModel::new("users", "users", Domain::SecurityAudit).with_column(column(
                "id",
                "uuid",
                Sensitivity::Internal,
            )),
        );
        let scope = MerchantScope::new("11111111-1111-4111-8111-111111111111");
        let options = CompilerOptions::new().with_merchant_scope(&scope);
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "users",
            "select": [{"alias": "id", "column": "id"}]
        }));
        assert_eq!(
            compile_dataset_query(&ds, &catalog, &Map::new(), &options)
                .unwrap_err()
                .message(),
            "MERCHANT_SCOPE_MODEL_NOT_ALLOWED: \"users\""
        );
    }

    #[test]
    fn case_when_enum_casts_numeric_then_values_and_pushes_value_before_key() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [
                {"alias": "currency", "column": "currency"},
                {"alias": "debits", "column": "direction", "expression": "CASE_WHEN_ENUM",
                 "case_map": {"DEBIT": 1, "CREDIT": 0}, "aggregate": "SUM"}
            ],
            "group_by": ["currency"]
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled.sql.contains(
            "CASE WHEN \"pa\".\"direction\" = $2::\"JournalDirection\" THEN $1::numeric WHEN \"pa\".\"direction\" = $4::\"JournalDirection\" THEN $3::numeric ELSE NULL END"
        ));
        assert_eq!(
            compiled.values(),
            vec![json!(1), json!("DEBIT"), json!(0), json!("CREDIT")]
        );
        assert!(compiled.sql.contains("SUM(CASE WHEN"));

        // GROUP BY the CASE alias groups by the underlying column.
        let grouped = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [
                {"alias": "bucket", "column": "direction", "expression": "CASE_WHEN_ENUM", "case_map": {"DEBIT": "OUT"}},
                {"alias": "n", "column": "id", "aggregate": "COUNT"}
            ],
            "group_by": ["bucket"]
        }));
        let compiled =
            compile_dataset_query(&grouped, &catalog(), &Map::new(), &CompilerOptions::new())
                .expect("compiles");
        assert!(compiled.sql.contains("GROUP BY \"pa\".\"direction\""));
        assert!(!compiled.sql.contains("GROUP BY CASE"));
    }

    #[test]
    fn minor_unit_and_signed_amount_expressions() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [
                {"alias": "amount", "column": "amount_minor", "expression": "MINOR_TO_MAJOR_DECIMAL"},
                {"alias": "signed", "column": "amount_minor", "expression": "SIGNED_JOURNAL_AMOUNT", "aggregate": "SUM"},
                {"alias": "age", "column": "created_at", "expression": "AGE_DAYS", "aggregate": "AVG"}
            ]
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled.sql.contains(
            "ROUND((ROUND((\"pa\".\"amount_minor\"::numeric * 1000))::numeric / 1000.0), 3)"
        ));
        assert!(compiled
            .sql
            .contains("CASE WHEN \"pa\".\"direction\" = 'DEBIT' THEN ROUND((\"pa\".\"amount_minor\"::numeric * 1000)) ELSE -(ROUND((\"pa\".\"amount_minor\"::numeric * 1000))) END"));
        assert!(compiled
            .sql
            .contains("EXTRACT(EPOCH FROM (CURRENT_TIMESTAMP -"));
        assert!(compiled.sql.contains("AVG("));

        let bad = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "select": [{"alias": "x", "column": "currency", "expression": "MINOR_TO_MAJOR_DECIMAL"}]
        }));
        assert_eq!(
            compile_dataset_query(&bad, &catalog(), &Map::new(), &CompilerOptions::new())
                .unwrap_err()
                .message(),
            "MINOR_TO_MAJOR_REQUIRES_MINOR_COLUMN: \"currency\""
        );
    }

    #[test]
    fn enum_predicates_carry_an_explicit_cast_for_the_text_bind() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}],
            "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                {"kind": "PREDICATE", "column": "status", "op": "eq",
                 "binding": {"source": "LITERAL", "value": "SUCCEEDED"}},
                {"kind": "PREDICATE", "column": "status", "op": "in",
                 "binding": {"source": "LITERAL", "value": ["SUCCEEDED", "FAILED"]}}
            ]}
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled
            .sql
            .contains("\"pa\".\"status\" = $1::\"AttemptStatus\""));
        assert!(compiled
            .sql
            .contains("\"pa\".\"status\" IN ($2::\"AttemptStatus\", $3::\"AttemptStatus\")"));
        assert_eq!(
            compiled.binds[0].hint,
            SqlTypeHint::Enum("AttemptStatus".to_owned())
        );
        assert_eq!(compiled.values()[0], json!("SUCCEEDED"));
    }

    #[test]
    fn date_trunc_group_by_expands_the_expression() {
        let ds = dataset(json!({
            "dataset_id": "days",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [
                {"alias": "day", "column": "created_at", "expression": "DATE_TRUNC_DAY"},
                {"alias": "n", "column": "id", "aggregate": "COUNT"}
            ],
            "group_by": ["day"]
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled
            .sql
            .contains("GROUP BY date_trunc('day', \"pa\".\"created_at\")"));
    }

    #[test]
    fn having_compiles_the_aggregate_without_its_alias() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [
                {"alias": "currency", "column": "currency"},
                {"alias": "total", "column": "amount_minor", "aggregate": "SUM"}
            ],
            "group_by": ["currency"],
            "having": [{"select_alias": "total", "op": "gte", "value": 1000}]
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled.sql.contains(
            "HAVING COALESCE(SUM(ROUND((\"pa\".\"amount_minor\"::numeric * 1000))), 0) >= $1"
        ));
        assert_eq!(compiled.values(), vec![json!(1000)]);
    }

    #[test]
    fn window_functions_run_before_order_and_limit_and_hide_extra_columns() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [
                {"alias": "currency", "column": "currency"},
                {"alias": "total", "column": "amount_minor", "aggregate": "SUM"}
            ],
            "group_by": ["currency"],
            "window_fields": [
                {"alias": "running", "window_fn": "RUNNING_SUM", "target_field": "total",
                 "order_by": [{"field": "total", "direction": "DESC"}]},
                {"alias": "rank", "window_fn": "ROW_NUMBER", "target_field": "total"},
                {"alias": "share", "window_fn": "PERCENT_OF_TOTAL", "target_field": "total",
                 "partition_by": ["currency"]}
            ],
            "order_by": [{"field": "total", "direction": "DESC"}],
            "limit": 25
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled
            .sql
            .starts_with("SELECT \"_base\".\"currency\", \"_base\".\"total\","));
        assert!(compiled.sql.contains(
            "SUM(\"_base\".\"total\") OVER (ORDER BY \"_base\".\"total\" DESC) AS \"running\""
        ));
        assert!(compiled.sql.contains("ROW_NUMBER() OVER () AS \"rank\""));
        assert!(compiled
            .sql
            .contains("ROUND((\"_base\".\"total\"::numeric * 100.0) / NULLIF(SUM(\"_base\".\"total\") OVER (PARTITION BY \"_base\".\"currency\"), 0), 2) AS \"share\""));
        assert!(compiled.sql.contains("FROM (SELECT "));
        assert!(compiled
            .sql
            .contains("ORDER BY \"_base\".\"total\" DESC LIMIT 25"));
        // The inner query must not carry ORDER BY/LIMIT.
        let inner = compiled
            .sql
            .split("FROM (")
            .nth(1)
            .and_then(|rest| rest.split(") AS \"_base\"").next())
            .expect("inner query");
        assert!(!inner.contains("LIMIT"));
        assert!(!inner.contains("ORDER BY"));
    }

    #[test]
    fn window_referencing_an_unselected_base_column_keeps_it_private() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}],
            "window_fields": [{"alias": "running", "window_fn": "RUNNING_SUM", "target_field": "amount_minor"}],
            "order_by": [{"field": "created_at", "direction": "ASC"}]
        }));
        let compiled = compile_dataset_query(&ds, &catalog(), &Map::new(), &CompilerOptions::new())
            .expect("compiles");
        assert!(compiled.sql.contains("AS \"__w_amount_minor\""));
        assert!(compiled.sql.contains("AS \"__w_created_at\""));
        // Never projected by the outer query.
        let outer = compiled.sql.split("FROM (").next().expect("outer");
        assert!(!outer.contains("AS \"__w_amount_minor\""));
        assert!(!outer.contains("AS \"__w_created_at\""));
        assert!(compiled
            .sql
            .contains("ORDER BY \"_base\".\"__w_created_at\" ASC"));
    }

    #[test]
    fn context_bindings_resolve_to_the_actor_clock_and_currency() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}],
            "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                {"kind": "PREDICATE", "column": "merchant_id", "op": "eq",
                 "binding": {"source": "CONTEXT", "context_key": "ACTOR_USER_ID"}},
                {"kind": "PREDICATE", "column": "created_at", "op": "gte",
                 "binding": {"source": "CONTEXT", "context_key": "TODAY_START_UTC"}},
                {"kind": "PREDICATE", "column": "currency", "op": "eq",
                 "binding": {"source": "CONTEXT", "context_key": "DEFAULT_CURRENCY"}},
                {"kind": "PREDICATE", "column": "created_at", "op": "lt",
                 "binding": {"source": "CONTEXT", "context_key": "NOW_UTC"}}
            ]}
        }));
        let options = CompilerOptions::new()
            .with_actor("99999999-9999-4999-8999-999999999999")
            .with_now("2026-03-15T10:20:30.400Z")
            .with_default_currency("LYD");
        let compiled =
            compile_dataset_query(&ds, &catalog(), &Map::new(), &options).expect("compiles");
        assert_eq!(
            compiled.values(),
            vec![
                json!("99999999-9999-4999-8999-999999999999"),
                json!("2026-03-15T00:00:00.000Z"),
                json!("LYD"),
                json!("2026-03-15T10:20:30.400Z"),
            ]
        );
    }

    #[test]
    fn date_range_binding_splits_start_end_and_both() {
        let build = |bound: &str, op: &str| {
            dataset(json!({
                "dataset_id": "d",
                "from_model": "payment_attempts",
                "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}],
                "where": {"kind": "PREDICATE", "column": "created_at", "op": op,
                    "binding": {"source": "INPUT", "input_key": "period", "range_bound": bound}}
            }))
        };
        let inputs = json!({"period": {"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}});
        let inputs = inputs.as_object().expect("object");
        let both = compile_dataset_query(
            &build("BOTH", "between"),
            &catalog(),
            inputs,
            &CompilerOptions::new(),
        )
        .expect("compiles");
        assert_eq!(
            both.values(),
            vec![
                json!("2026-01-01T00:00:00.000Z"),
                json!("2026-01-31T23:59:59.999Z")
            ]
        );
        let start = compile_dataset_query(
            &build("START", "gte"),
            &catalog(),
            inputs,
            &CompilerOptions::new(),
        )
        .expect("compiles");
        assert_eq!(start.values(), vec![json!("2026-01-01T00:00:00.000Z")]);
        let end = compile_dataset_query(
            &build("END", "lte"),
            &catalog(),
            inputs,
            &CompilerOptions::new(),
        )
        .expect("compiles");
        assert_eq!(end.values(), vec![json!("2026-01-31T23:59:59.999Z")]);
    }

    #[test]
    fn between_requires_a_range_pair() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}],
            "where": {"kind": "PREDICATE", "column": "created_at", "op": "between",
                "binding": {"source": "INPUT", "input_key": "period"}}
        }));
        let inputs = json!({"period": "2026-01-01"});
        assert_eq!(
            compile_dataset_query(
                &ds,
                &catalog(),
                inputs.as_object().expect("object"),
                &CompilerOptions::new()
            )
            .unwrap_err()
            .message(),
            "BETWEEN_REQUIRES_RANGE_PAIR: \"created_at\""
        );
    }

    #[test]
    fn generated_sql_never_carries_a_dml_keyword() {
        let mut specs = Vec::new();
        let base = json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "joins": [{"join_type": "LEFT", "relation_name": "merchant", "target_model": "merchants", "alias": "m"}],
            "select": [
                {"alias": "name", "table_alias": "m", "column": "trade_name"},
                {"alias": "n", "column": "id", "aggregate": "COUNT"},
                {"alias": "buckets", "column": "status", "expression": "CASE_WHEN_ENUM", "case_map": {"SUCCEEDED": 1}, "aggregate": "SUM"}
            ],
            "group_by": ["name"],
            "where": {"kind": "GROUP", "logic": "OR", "conditions": [
                {"kind": "PREDICATE", "column": "currency", "op": "in",
                 "binding": {"source": "LITERAL", "value": ["LYD", "USD"]}},
                {"kind": "PREDICATE", "column": "created_at", "op": "between",
                 "binding": {"source": "LITERAL", "value": ["2026-01-01", "2026-01-31"]}}
            ]},
            "window_fields": [{"alias": "running", "window_fn": "RUNNING_SUM", "target_field": "n"}],
            "order_by": [{"field": "n", "direction": "DESC"}]
        });
        specs.push(dataset(base));
        let scope = MerchantScope::new("11111111-1111-4111-8111-111111111111");
        let options = CompilerOptions::new().with_merchant_scope(&scope);
        let mut compiled_count = 0;
        for spec in &specs {
            for options in [CompilerOptions::new(), options.clone()] {
                let compiled = compile_dataset_query(spec, &catalog(), &Map::new(), &options)
                    .expect("compiles");
                assert!(compiled.sql.trim_start().starts_with("SELECT"));
                assert!(!compiled.sql.contains(';'));
                assert!(
                    !crate::sql::contains_forbidden_sql_token(&compiled.sql),
                    "compiled SQL tripped the guard: {}",
                    compiled.sql
                );
                compiled_count += 1;
            }
        }
        assert_eq!(compiled_count, 2);
    }

    #[test]
    fn unsafe_alias_is_rejected() {
        let ds = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "from_alias": "pa",
            "select": [{"alias": "n", "column": "id", "aggregate": "COUNT"}]
        }));
        let mut model = attempt_model();
        model.columns.insert(
            "weird".to_owned(),
            CatalogColumn::new("weird", Sensitivity::Internal).with_db_column("bad name"),
        );
        let mut catalog = Catalog::new().with_model(model);
        catalog
            .models
            .insert("merchants".to_owned(), merchant_model());
        let ds_weird = dataset(json!({
            "dataset_id": "d",
            "from_model": "payment_attempts",
            "select": [{"alias": "w", "column": "weird"}]
        }));
        assert_eq!(
            compile_dataset_query(&ds_weird, &catalog, &Map::new(), &CompilerOptions::new())
                .unwrap_err()
                .message(),
            "UNSAFE_SQL_IDENTIFIER: \"bad name\""
        );
        // Baseline spec still compiles against the same catalog.
        assert!(compile_dataset_query(&ds, &catalog, &Map::new(), &CompilerOptions::new()).is_ok());
    }
}
