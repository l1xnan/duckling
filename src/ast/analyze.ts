import { Parser } from '@/ast';
import { Node } from 'web-tree-sitter';
import type { DialectRef } from '@/lib/connectionRef';

/**
 * 表示 SQL 解析器在光标位置识别出的上下文类型。
 */
export enum ContextType {
  /** 未知或不明确的上下文 */
  UNKNOWN = 'UNKNOWN',

  /** 预期输入数据库名称 */
  DATABASE = 'DATABASE',

  /** 预期输入模式名称 (如果数据库支持) */
  SCHEMA = 'SCHEMA',

  /** 预期输入表名称 */
  TABLE = 'TABLE',

  /** 预期输入视图名称 */
  VIEW = 'VIEW', // 类似于表

  /** 预期输入列名称 */
  COLUMN = 'COLUMN',

  /** 预期输入函数名称 */
  FUNCTION = 'FUNCTION',

  /** 预期输入关键字 (SELECT, FROM, WHERE 等) */
  KEYWORD = 'KEYWORD',

  /** 预期输入别名 (通常在 AS 后面) */
  ALIAS_TABLE = 'ALIAS_TABLE', // 用于表别名
  ALIAS_COLUMN = 'ALIAS_COLUMN', // 用于列别名

  // 可以根据需要扩展更多类型, 例如 PROCEDURE, TRIGGER, INDEX 等
}

export type ColumnInfo = { name: string; type: string };

/** catalog/database → schema → table → columns. Flat `tables` stays the sidebar key. */
export type TableSchemaMap = Record<
  string,
  Record<string, Record<string, ColumnInfo[]>>
>;

export type CompleteMetaType = {
  defaultDatabase?: string;
  prefixCode?: string;
  tables?: Record<string, Record<string, ColumnInfo[]>>;
  tableSchemas?: TableSchemaMap;
  keywords?: string[];
  functions?: string[];
  operators?: string[];
  /** Connection reference for on-demand file column resolution. */
  dialect?: DialectRef;
};

type TableType = {
  table_reference?: string | null;
  database?: string;
  schema?: string | null;
  name?: string | null;
  alias?: string | null;
  /** Full table-function expression, e.g. `read_parquet('data.parquet')` */
  fileFunction?: string | null;
  /** Columns projected by a CTE or subquery, when the catalog has no entry. */
  cteColumns?: ColumnInfo[];
};

export type SqlContext = {
  type: ContextType;
  stmt: string;

  database?: string;
  schema?: string;
  /** Cursor is immediately after `.` (`db.`, `schema.`, `alias.`). */
  qualified?: boolean;
  tablesInScope?: TableType[];
  /** CTE names visible outside their own body. */
  cteTables?: TableType[];
  /** Explicit SELECT-list aliases for GROUP BY / ORDER BY / HAVING. */
  selectAliases?: string[];
};

export type SuggestionType = {
  type: ContextType;
  label: string;
  insertText?: string;
  detail?: string;
  /** Insert as snippet (cursor placed on `$0`). */
  snippet?: boolean;
  /**
   * Monaco sort bucket.
   * 0 in-scope columns/aliases, 1 current tables/operators, 2 other catalogs,
   * 3 functions, z keywords.
   */
  sortGroup?: string;
};

export function get_tables(
  parser: Parser,
  from_clause: Node | null,
): TableType[] {
  if (!from_clause) {
    return [];
  }

  const results: TableType[] = [];

  // Query 1: Regular table references (existing)
  const tableSource = `
  (
    (relation
      (object_reference
        database: (identifier)? @database
        schema: (identifier)? @schema
        name: (identifier)? @name
      )? @table
      (_)*
      alias: (identifier)? @alias_name
    ) @relation
  )
  `;
  const tableQuery = parser.query(tableSource);
  const tableCaptures = tableQuery.captures(from_clause);
  let currentRelation: TableType = {};
  for (const { name, node } of tableCaptures) {
    switch (name) {
      case 'relation':
        currentRelation = { table_reference: null, alias: null };
        if (!relationInScope(node, from_clause)) {
          break;
        }
        attachSubqueryColumns(currentRelation, node);
        results.push(currentRelation);
        break;
      case 'table':
        currentRelation.table_reference = node.text;
        break;
      case 'database':
        currentRelation.database = node.text;
        break;
      case 'schema':
        currentRelation.schema = node.text;
        break;
      case 'name':
        currentRelation.name = node.text;
        break;
      case 'alias_name':
        currentRelation.alias = node.text;
        break;
    }
  }

  // Query 2: File function calls — `read_parquet('path')`, `read_csv('path')`, etc.
  const fileFuncSource = `
  (
    (relation
      (invocation
        (object_reference
          name: (identifier) @func_name
        )
        (term
          value: (literal) @file_arg
        )
      ) @table
      (_)*
      alias: (identifier)? @alias_name
    ) @relation
  )
  `;
  const fileFuncQuery = parser.query(fileFuncSource);
  const fileFuncCaptures = fileFuncQuery.captures(from_clause);
  let currentFileFunc: TableType = {};
  for (const { name, node } of fileFuncCaptures) {
    switch (name) {
      case 'relation':
        currentFileFunc = { table_reference: null, alias: null };
        if (!relationInScope(node, from_clause)) {
          break;
        }
        results.push(currentFileFunc);
        break;
      case 'table':
        currentFileFunc.table_reference = node.text;
        break;
      case 'func_name': {
        // Store the full invocation expression as fileFunction
        // The parent (invocation) node contains the full text like `read_parquet('path')`
        const invocationNode = node.parent?.parent; // identifier -> object_reference -> invocation
        if (invocationNode?.type === 'invocation') {
          currentFileFunc.fileFunction = invocationNode.text;
        }
        currentFileFunc.name = node.text;
        break;
      }
      case 'file_arg':
        // The literal value (e.g., 'data.parquet') — used as the primary path source
        // Already captured via func_name's invocation parent
        break;
      case 'alias_name':
        currentFileFunc.alias = node.text;
        break;
    }
  }

  // Query 3: Path literals — `FROM 'path/to/file.parquet'`
  const pathLiteralSource = `
  (
    (relation
      (table_path
        path: (identifier) @file_path
      )
    ) @relation
  )
  `;
  const pathQuery = parser.query(pathLiteralSource);
  const pathCaptures = pathQuery.captures(from_clause);
  let currentPath: TableType = {};
  for (const { name, node } of pathCaptures) {
    switch (name) {
      case 'relation':
        currentPath = { table_reference: null, alias: null };
        if (!relationInScope(node, from_clause)) {
          break;
        }
        results.push(currentPath);
        break;
      case 'file_path': {
        // table_path.path is an alias of _single_quote_string → text includes quotes
        const raw = node.text;
        const cleanPath = raw.replace(/^['"]|['"]$/g, '');
        currentPath.fileFunction = file_path_to_function(cleanPath);
        currentPath.name = cleanPath;
        break;
      }
    }
  }

  appendSubqueryRelations(from_clause, results);
  return results;
}

/** Tree-sitter queries miss `FROM (select ...) alias` because there is no object_reference. */
function appendSubqueryRelations(fromClause: Node, results: TableType[]) {
  const walk = (node: Node) => {
    if (node.type === 'subquery' || node.type === 'cte') return;
    if (node.type === 'relation' && relationInScope(node, fromClause)) {
      const subquery = namedChildren(node).find((child) => child.type === 'subquery');
      if (subquery) {
        const alias =
          node.childForFieldName('alias')?.text ??
          namedChildren(node).find((child) => child.type === 'identifier')?.text ??
          null;
        const already = results.some(
          (table) => table.alias === alias && table.cteColumns && table.cteColumns.length > 0,
        );
        if (!already) {
          const select = namedChildren(subquery).find((child) => child.type === 'select');
          results.push({
            table_reference: node.text,
            alias,
            cteColumns: outputNames(select ?? null),
          });
        }
      }
    }
    for (const child of namedChildren(node)) {
      if (child.type === 'subquery' || child.type === 'cte') continue;
      walk(child);
    }
  };
  walk(fromClause);
}

/** Convert a file path to the corresponding DuckDB read_xxx() expression. */
export function file_path_to_function(path: string): string {
  const ext = path.split('.').pop()?.toLowerCase() ?? '';
  switch (ext) {
    case 'parquet':
      return `read_parquet('${path}')`;
    case 'csv':
      return `read_csv('${path}')`;
    case 'tsv':
      return `read_csv('${path}', delim='\\t')`;
    case 'json':
    case 'jsonl':
      return `read_json('${path}')`;
    case 'xlsx':
      return `read_xlsx('${path}')`;
    default:
      return `'${path}'`;
  }
}

export function insertUnderscore(text: string, offset: number): string {
  return text.slice(0, offset) + '_' + text.slice(offset);
}

export function getFieldNameOfNode(node: Node | null): string | null {
  if (!node || !node.parent) {
    return null;
  }
  const parent = node.parent;
  for (let i = 0; i < parent.childCount; i++) {
    // Node.equals() 比较节点内容和位置，比比较 id 更可靠
    if (parent.child(i)?.id == node.id) {
      return parent.fieldNameForChild(i);
    }
  }
  return null; // 如果未找到或不是命名字段
}

function namedChildren(node: Node): Node[] {
  const out: Node[] = [];
  for (let i = 0; i < node.namedChildCount; i++) {
    const child = node.namedChild(i);
    if (child) out.push(child);
  }
  return out;
}

function fieldText(node: Node, field: string): string | undefined {
  return node.childForFieldName(field)?.text;
}

/** Relations inside a nested subquery or CTE are not in the outer FROM scope. */
function relationInScope(relation: Node, root: Node): boolean {
  let current: Node | null = relation.parent;
  while (current && current.id !== root.id) {
    if (current.type === 'subquery' || current.type === 'cte') {
      return false;
    }
    current = current.parent;
  }
  return true;
}

function selectExpression(selectNode: Node | null): Node | null {
  if (!selectNode) return null;
  return (
    selectNode.childForFieldName('select_expression') ??
    namedChildren(selectNode).find((child) => child.type === 'select_expression') ??
    null
  );
}

/** Output names of a SELECT list: alias when present, otherwise a bare field. */
function outputNames(selectNode: Node | null): ColumnInfo[] {
  const expr = selectExpression(selectNode);
  if (!expr) return [];
  const cols: ColumnInfo[] = [];
  for (const term of namedChildren(expr)) {
    if (term.type !== 'term') continue;
    const alias = term.childForFieldName('alias');
    if (alias?.text && alias.text !== '_') {
      cols.push({ name: alias.text, type: '' });
      continue;
    }
    const field = namedChildren(term).find((child) => child.type === 'field');
    const nameNode = field?.childForFieldName('name');
    if (nameNode?.type === 'identifier' && nameNode.text !== '_') {
      cols.push({ name: nameNode.text, type: '' });
    }
  }
  return cols;
}

function explicitAliases(selectNode: Node | null): string[] {
  const expr = selectExpression(selectNode);
  if (!expr) return [];
  const names: string[] = [];
  for (const term of namedChildren(expr)) {
    const alias = term.childForFieldName('alias')?.text;
    if (alias && alias !== '_') names.push(alias);
  }
  return names;
}

function attachSubqueryColumns(table: TableType, relation: Node) {
  const subquery = namedChildren(relation).find((child) => child.type === 'subquery');
  if (!subquery) return;
  const select = namedChildren(subquery).find((child) => child.type === 'select');
  table.cteColumns = outputNames(select ?? null);
}

function siblingSelect(clause: Node): Node | null {
  const parent = clause.parent;
  if (!parent) return null;
  return namedChildren(parent).find((child) => child.type === 'select') ?? null;
}

/** Nearest FROM that belongs to this clause, not an outer query. */
function nearestFrom(start: Node): Node | null {
  if (start.type === 'from') return start;
  const parent = start.parent;
  if (!parent) return null;
  if (parent.type === 'from') return parent;
  const direct = namedChildren(parent).find((child) => child.type === 'from');
  if (direct) return direct;
  if (
    parent.type === 'statement' ||
    parent.type === 'subquery' ||
    parent.type === 'cte'
  ) {
    return null;
  }
  return nearestFrom(parent);
}

function tableFromRef(node: Node): TableType {
  return {
    table_reference: node.text,
    database: fieldText(node, 'database'),
    schema: fieldText(node, 'schema'),
    name: fieldText(node, 'name'),
    alias: null,
  };
}

function tablesOfFrom(parser: Parser, fromNode: Node | null): TableType[] {
  if (!fromNode) return [];
  const tables = get_tables(parser, fromNode);
  if (tables.length > 0) return tables;
  return namedChildren(fromNode)
    .filter((child) => child.type === 'object_reference')
    .map(tableFromRef);
}

function collectCtes(node: Node | null, position: number): TableType[] {
  const out: TableType[] = [];
  const seen = new Set<string>();
  let current = node;
  while (current) {
    if (current.type === 'statement') {
      for (const child of namedChildren(current)) {
        if (child.type !== 'cte') continue;
        if (position >= child.startIndex && position < child.endIndex) continue;
        const name = namedChildren(child).find((item) => item.type === 'identifier')
          ?.text;
        if (!name || seen.has(name)) continue;
        seen.add(name);
        const inner = namedChildren(child).find((item) => item.type === 'statement');
        const select =
          inner && namedChildren(inner).find((item) => item.type === 'select');
        out.push({
          name,
          table_reference: name,
          alias: null,
          cteColumns: outputNames(select ?? null),
        });
      }
    }
    current = current.parent;
  }
  return out;
}

function withCtes(tables: TableType[], ctes: TableType[]): TableType[] {
  return tables.map((table) => {
    const cte = ctes.find(
      (item) => item.name && (item.name === table.name || item.name === table.alias),
    );
    if (!cte?.cteColumns?.length || table.cteColumns?.length) return table;
    return { ...table, cteColumns: cte.cteColumns };
  });
}

function findObjectRef(node: Node | null): Node | null {
  let current = node;
  while (current) {
    if (current.type === 'object_reference') return current;
    current = current.parent;
  }
  return null;
}

function afterHaving(groupBy: Node, position: number): boolean {
  for (let i = 0; i < groupBy.childCount; i++) {
    const child = groupBy.child(i);
    if (child?.type === 'keyword_having' && position >= child.endIndex) {
      return true;
    }
  }
  return false;
}

function inColumnList(node: Node | null, insertNode: Node): boolean {
  let current = node;
  while (current && current.id !== insertNode.id) {
    if (current.type === 'column') return true;
    if (
      current.type === 'list' &&
      namedChildren(current).some((child) => child.type === 'column')
    ) {
      return true;
    }
    current = current.parent;
  }
  return false;
}

function nodeContains(node: Node, position: number): boolean {
  return position >= node.startIndex && position < node.endIndex;
}

function tableContext(
  stmt: string,
  cursor: Node | null,
  sql: string,
  position: number,
): SqlContext {
  const ref = findObjectRef(cursor);
  return {
    type: ContextType.TABLE,
    stmt,
    database: ref ? fieldText(ref, 'database') : undefined,
    schema: ref ? fieldText(ref, 'schema') : undefined,
    qualified: sql[position - 1] === '.',
    cteTables: collectCtes(cursor, position),
  };
}

function columnContext(
  parser: Parser,
  clause: Node,
  stmt: string,
  sql: string,
  position: number,
  cursor: Node | null,
  withAliases: boolean,
): SqlContext {
  const ctes = collectCtes(clause, position);
  let tables = withCtes(tablesOfFrom(parser, nearestFrom(clause)), ctes);
  const qualified = sql[position - 1] === '.';
  if (qualified) {
    const key = cursor?.previousNamedSibling?.text;
    tables = filterTable(key, tables);
  }
  return {
    type: ContextType.COLUMN,
    stmt,
    qualified,
    tablesInScope: tables,
    cteTables: ctes,
    selectAliases: withAliases ? explicitAliases(siblingSelect(clause)) : undefined,
  };
}

export function analyzeContext(
  parser: Parser,
  sql: string,
  position: number,
): SqlContext | null {
  const tree = parser.parse(sql);
  const rootNode = tree?.rootNode;
  if (!rootNode) {
    return null;
  }
  const _node = rootNode.descendantForIndex(position, position);
  const fieldName = getFieldNameOfNode(_node);
  if (fieldName == 'alias') {
    return null;
  }
  let leafNode = _node;
  while (leafNode) {
    if (leafNode.type == 'column') {
      const insert = findParentNode(leafNode, 'insert');
      if (insert) {
        const target = namedChildren(insert).find(
          (child) => child.type === 'object_reference',
        );
        return {
          type: ContextType.COLUMN,
          stmt: 'insert',
          tablesInScope: target ? [tableFromRef(target)] : [],
        };
      }
    }
    if (leafNode.type == 'join_condition') {
      return columnContext(
        parser,
        leafNode,
        'join_condition',
        sql,
        position,
        _node,
        false,
      );
    }
    if (leafNode.type == 'insert') {
      if (inColumnList(_node, leafNode)) {
        const target = namedChildren(leafNode).find(
          (child) => child.type === 'object_reference',
        );
        return {
          type: ContextType.COLUMN,
          stmt: 'insert',
          tablesInScope: target ? [tableFromRef(target)] : [],
        };
      }
      const target = namedChildren(leafNode).find(
        (child) => child.type === 'object_reference',
      );
      if (target && nodeContains(target, position)) {
        return tableContext('insert', _node, sql, position);
      }
    }
    if (leafNode.type == 'update') {
      const relation = namedChildren(leafNode).find((child) => child.type === 'relation');
      if (relation && nodeContains(relation, position)) {
        return tableContext('update', _node, sql, position);
      }
      const target = relation
        ? namedChildren(relation).find((child) => child.type === 'object_reference')
        : undefined;
      return {
        type: ContextType.COLUMN,
        stmt: 'update',
        tablesInScope: target ? [tableFromRef(target)] : [],
        cteTables: collectCtes(leafNode, position),
      };
    }
    if (leafNode.type == 'from') {
      const deleting = leafNode.parent
        ? namedChildren(leafNode.parent).some((child) => child.type === 'delete')
        : false;
      const stmt = deleting ? 'delete' : 'from';
      if (_node?.text.startsWith(`'`)) {
        return {
          stmt,
          type: ContextType.TABLE,
          cteTables: collectCtes(_node, position),
        };
      }
      return tableContext(stmt, _node, sql, position);
    }
    if (leafNode.type == 'select') {
      return columnContext(parser, leafNode, 'select', sql, position, _node, false);
    }
    if (leafNode.type == 'where') {
      return columnContext(parser, leafNode, 'where', sql, position, _node, false);
    }
    if (leafNode.type == 'order_by') {
      return columnContext(parser, leafNode, 'order_by', sql, position, _node, true);
    }
    if (leafNode.type == 'group_by') {
      const stmt = afterHaving(leafNode, position) ? 'having' : 'group_by';
      return columnContext(parser, leafNode, stmt, sql, position, _node, true);
    }

    leafNode = leafNode.parent;
  }
  return null;
}

const DEFAULT_SCHEMAS = new Set(['main', 'public']);

type QualifierHit =
  | { kind: 'schemas'; names: string[] }
  | { kind: 'tables'; database: string; schema?: string };

/** What `qualifier.` should list: child schemas, or the tables under it. */
export function classifyQualifier(
  meta: CompleteMetaType,
  qualifier: string,
): QualifierHit {
  const nested = meta.tableSchemas?.[qualifier];
  if (nested) {
    const names = Object.keys(nested);
    if (names.length > 1) {
      return { kind: 'schemas', names };
    }
    return { kind: 'tables', database: qualifier, schema: names[0] };
  }
  if (meta.tables?.[qualifier]) {
    return { kind: 'tables', database: qualifier };
  }
  for (const [database, schemas] of Object.entries(meta.tableSchemas ?? {})) {
    if (schemas[qualifier]) {
      return { kind: 'tables', database, schema: qualifier };
    }
  }
  return { kind: 'tables', database: qualifier };
}

/** Turn a qualified TABLE context into SCHEMA when the next identifier is a schema. */
export function refineContext(
  ctx: SqlContext,
  meta: CompleteMetaType,
): SqlContext {
  if (ctx.type !== ContextType.TABLE || !ctx.qualified) return ctx;
  if (ctx.database && ctx.schema) return ctx;
  const qualifier = ctx.schema ?? ctx.database;
  if (!qualifier) return ctx;
  const hit = classifyQualifier(meta, qualifier);
  if (hit.kind === 'schemas') {
    return { ...ctx, type: ContextType.SCHEMA, database: qualifier };
  }
  return ctx;
}

/** Quote identifiers that are not plain SQL names. Postgres uses double quotes. */
export function quoteIdent(name: string, dialect?: string): string {
  if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) return name;
  if (dialect === 'postgres' || dialect === 'cockroachdb' || dialect === 'cassandra') {
    return `"${name.replace(/"/g, '""')}"`;
  }
  if (dialect === 'mssql') return `[${name.replace(/]/g, ']]')}]`;
  return `\`${name.replace(/`/g, '``')}\``;
}

export const normalize = (name: string) => quoteIdent(name);

function schemaIsDefault(schema: string | undefined, database: string): boolean {
  if (!schema) return true;
  return schema === database || DEFAULT_SCHEMAS.has(schema);
}

function columnsFor(table: TableType, meta: CompleteMetaType): ColumnInfo[] {
  if (table.cteColumns) return table.cteColumns;
  if (!table.name || table.fileFunction) return [];
  const name = table.name;
  if (table.database && table.schema) {
    const hit = meta.tableSchemas?.[table.database]?.[table.schema]?.[name];
    if (hit) return hit;
  }
  if (table.schema) {
    const byKey = meta.tables?.[table.schema]?.[name];
    if (byKey) return byKey;
    const db = table.database || meta.defaultDatabase || '';
    const nested = meta.tableSchemas?.[db]?.[table.schema]?.[name];
    if (nested) return nested;
    for (const schemas of Object.values(meta.tableSchemas ?? {})) {
      const hit = schemas[table.schema]?.[name];
      if (hit) return hit;
    }
  }
  if (table.database) {
    const hit = meta.tables?.[table.database]?.[name];
    if (hit) return hit;
  }
  const fallback = meta.tables?.[meta.defaultDatabase ?? '']?.[name];
  if (fallback) return fallback;
  const found: ColumnInfo[][] = [];
  for (const tables of Object.values(meta.tables ?? {})) {
    if (tables[name]) found.push(tables[name]);
  }
  return found.length === 1 ? found[0] : [];
}

function tableMap(
  meta: CompleteMetaType,
  database: string,
  schema?: string,
): Record<string, ColumnInfo[]> {
  if (schema && meta.tableSchemas?.[database]?.[schema]) {
    return meta.tableSchemas[database][schema];
  }
  return meta.tables?.[database] ?? {};
}

function pushTable(
  suggestions: SuggestionType[],
  database: string,
  schema: string | undefined,
  table: string,
  meta: CompleteMetaType,
  dialect: string | undefined,
  qualified: boolean,
) {
  const quoted = quoteIdent(table, dialect);
  let label = quoted;
  if (!qualified && database) {
    const db = quoteIdent(database, dialect);
    if (schema && !schemaIsDefault(schema, database)) {
      label = `${db}.${quoteIdent(schema, dialect)}.${quoted}`;
    } else {
      label = `${db}.${quoted}`;
    }
  }
  const current = meta.defaultDatabase ?? '';
  const inCurrent = !database || !current || database === current;
  const sortGroup = inCurrent && schemaIsDefault(schema, database) ? '1' : '2';
  suggestions.push({
    type: ContextType.TABLE,
    label,
    insertText: label,
    sortGroup,
  });
}

function eachCatalogTable(
  meta: CompleteMetaType,
  visit: (database: string, schema: string | undefined, table: string) => void,
) {
  const covered = new Set<string>();
  for (const [database, bySchema] of Object.entries(meta.tableSchemas ?? {})) {
    for (const [schema, tables] of Object.entries(bySchema)) {
      for (const table of Object.keys(tables)) {
        covered.add(`${database}\0${table}`);
        visit(database, schema, table);
      }
    }
  }
  for (const [database, tables] of Object.entries(meta.tables ?? {})) {
    for (const table of Object.keys(tables)) {
      if (covered.has(`${database}\0${table}`)) continue;
      visit(database, undefined, table);
    }
  }
}

function databaseNames(meta: CompleteMetaType): string[] {
  const names = new Set<string>([
    ...Object.keys(meta.tables ?? {}),
    ...Object.keys(meta.tableSchemas ?? {}),
  ]);
  names.delete('');
  return [...names];
}

export function makeSuggestions(
  ctx: SqlContext,
  meta: CompleteMetaType,
  dialect?: string,
) {
  const suggestions: SuggestionType[] = [];
  const hasCatalog = Boolean(meta.tables || meta.tableSchemas);
  if (!hasCatalog && ctx.type === ContextType.TABLE && !ctx.qualified) {
    for (const cte of ctx.cteTables ?? []) {
      if (!cte.name) continue;
      suggestions.push({
        type: ContextType.TABLE,
        label: quoteIdent(cte.name, dialect),
        insertText: quoteIdent(cte.name, dialect),
        detail: 'CTE',
        sortGroup: '1',
      });
    }
    return suggestions;
  }
  if (!hasCatalog && ctx.type !== ContextType.COLUMN) {
    return suggestions;
  }

  if (ctx.type === ContextType.TABLE) {
    if (!ctx.qualified) {
      eachCatalogTable(meta, (database, schema, table) => {
        pushTable(suggestions, database, schema, table, meta, dialect, false);
      });
      if (databaseNames(meta).length > 1) {
        for (const name of databaseNames(meta)) {
          suggestions.push({
            type: ContextType.DATABASE,
            label: quoteIdent(name, dialect),
            insertText: quoteIdent(name, dialect),
            sortGroup: '2',
          });
        }
      }
      for (const [database, schemas] of Object.entries(meta.tableSchemas ?? {})) {
        for (const schema of Object.keys(schemas)) {
          if (schemaIsDefault(schema, database)) continue;
          suggestions.push({
            type: ContextType.SCHEMA,
            label: quoteIdent(schema, dialect),
            insertText: quoteIdent(schema, dialect),
            detail: database,
            sortGroup: '2',
          });
        }
      }
      for (const cte of ctx.cteTables ?? []) {
        if (!cte.name) continue;
        suggestions.push({
          type: ContextType.TABLE,
          label: quoteIdent(cte.name, dialect),
          insertText: quoteIdent(cte.name, dialect),
          detail: 'CTE',
          sortGroup: '1',
        });
      }
    } else if (ctx.database && ctx.schema) {
      for (const table of Object.keys(tableMap(meta, ctx.database, ctx.schema))) {
        pushTable(suggestions, ctx.database, ctx.schema, table, meta, dialect, true);
      }
    } else {
      const qualifier = ctx.schema ?? ctx.database ?? '';
      const hit = classifyQualifier(meta, qualifier);
      if (hit.kind === 'tables') {
        for (const table of Object.keys(tableMap(meta, hit.database, hit.schema))) {
          pushTable(suggestions, hit.database, hit.schema, table, meta, dialect, true);
        }
      }
    }
  } else if (ctx.type === ContextType.SCHEMA) {
    const names =
      ctx.database && meta.tableSchemas?.[ctx.database]
        ? Object.keys(meta.tableSchemas[ctx.database])
        : [];
    for (const name of names) {
      suggestions.push({
        type: ContextType.SCHEMA,
        label: quoteIdent(name, dialect),
        insertText: quoteIdent(name, dialect),
        detail: ctx.database,
        sortGroup: '1',
      });
    }
  } else if (ctx.type === ContextType.DATABASE) {
    for (const name of databaseNames(meta)) {
      suggestions.push({
        type: ContextType.DATABASE,
        label: quoteIdent(name, dialect),
        insertText: quoteIdent(name, dialect),
        sortGroup: '1',
      });
    }
  } else if (ctx.type === ContextType.COLUMN) {
    if (!ctx.qualified) {
      for (const table of ctx.tablesInScope ?? []) {
        if (!table.alias || table.alias === '_') continue;
        suggestions.push({
          type: ContextType.ALIAS_TABLE,
          label: table.alias,
          insertText: quoteIdent(table.alias, dialect),
          detail: table.name ?? undefined,
          sortGroup: '0',
        });
      }
    }
    const hits: {
      name: string;
      type: string;
      qualifier: string;
      source: string;
    }[] = [];
    for (const table of ctx.tablesInScope ?? []) {
      const qualifier = table.alias || table.name || '';
      const source = table.name || table.alias || qualifier;
      for (const column of columnsFor(table, meta)) {
        hits.push({
          name: column.name,
          type: column.type,
          qualifier,
          source,
        });
      }
    }
    const counts = new Map<string, number>();
    for (const hit of hits) {
      const key = hit.name.toLowerCase();
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    for (const hit of hits) {
      const ambiguous = (counts.get(hit.name.toLowerCase()) ?? 0) > 1;
      const quoted = quoteIdent(hit.name, dialect);
      const insert =
        ambiguous && hit.qualifier && !ctx.qualified
          ? `${quoteIdent(hit.qualifier, dialect)}.${quoted}`
          : quoted;
      const head = hit.source ? `${hit.source}.${hit.name}` : hit.name;
      suggestions.push({
        type: ContextType.COLUMN,
        label: hit.name,
        insertText: insert,
        detail: hit.type ? `${head} · ${hit.type}` : head,
        sortGroup: '0',
      });
    }
    for (const alias of ctx.selectAliases ?? []) {
      suggestions.push({
        type: ContextType.COLUMN,
        label: alias,
        insertText: quoteIdent(alias, dialect),
        detail: 'alias',
        sortGroup: '0',
      });
    }
  }

  return suggestions;
}

export function findParentNode(startNode: Node | null, type = 'statement') {
  if (!startNode) {
    return null;
  }
  let currentNode = startNode.parent; // 从父节点开始查找

  while (currentNode) {
    if (currentNode.type == type) {
      return currentNode;
    }
    // 继续向上查找
    currentNode = currentNode.parent;
  }

  // 遍历到根节点仍未找到
  return null;
}

export function formatPosition(node: Node | null) {
  if (!node) {
    return '[]';
  }
  const start = `[${node.startPosition.row}, ${node.startPosition.column}]`;
  const end = `[${node.endPosition.row}, ${node.endPosition.column}]`;
  return `${start} - ${end}`;
}

export function filterTable(_table: string | undefined, tables: TableType[]) {
  return tables.filter((t) => t.name == _table || t.alias == _table);
}

/**
 * 递归地将 SyntaxNode 及其子节点格式化为带缩进的字符串。
 *
 * @param node - 要格式化的节点。
 * @param options - 配置选项。
 * @param [options.includeAnonymous=false] 是否包含匿名节点 (如标点符号)。默认为 false，只显示命名节点。
 * @param [options.includeText=false] 是否在每行末尾包含节点的文本内容 (可能会截断)。默认为 false。
 * @param [options.maxTextLength=30] 如果 includeText 为 true，节点文本的最大显示长度。
 * @returns {string} 格式化后的字符串树。
 */
export function formatNodeTree(
  node: Node,
  { includeAnonymous = false, includeText = false, maxTextLength = 30 } = {},
): string {
  if (!node) {
    return '<null node>';
  }

  // 内部递归函数
  function _recursiveToString(
    currentNode: Node,
    indentLevel: number,
    prefix: string,
  ) {
    const indent = '  '.repeat(indentLevel); // 每层缩进2个空格

    const position = formatPosition(currentNode);

    let textSuffix = '';
    if (includeText) {
      let text = currentNode.text.replace(/\s+/g, ' '); // 将连续空白替换为单个空格
      if (text.length > maxTextLength) {
        text = text.substring(0, maxTextLength) + '...';
      }
      textSuffix = `  "${text}"`; // 在末尾添加文本预览
    }
    // 格式化当前节点行: 缩进 + 前缀(字段名) + 类型 + 范围 [+ 文本]
    let result = `${indent}${prefix}${currentNode.type} ${position}${textSuffix}\n`;

    // 选择要遍历的子节点：命名节点或所有节点
    const children = includeAnonymous
      ? currentNode.children
      : currentNode.namedChildren;
    // 递归处理子节点
    children.forEach((child, childIndex) => {
      // 获取子节点相对于父节点的字段名（如果有）
      const fieldName = currentNode.fieldNameForChild(childIndex);
      const childPrefix = fieldName ? `${fieldName}: ` : ''; // 如果有字段名，作为前缀
      // 递归调用，增加缩进级别
      result += _recursiveToString(child!, indentLevel + 1, childPrefix);
    });
    return result;
  }

  // 启动递归，初始缩进为0，无前缀
  return _recursiveToString(node, 0, '');
}
