import path from 'path';
import { describe, expect, it } from 'vitest';

import type { Parser } from '@/ast';
import {
  findStatementAtOffset,
  splitSqlBySemicolon,
  splitSqlStatements,
  statementGutterAnchors,
  statementHighlightBounds,
} from '@/lib/sql/splitStatements';

describe('splitSqlBySemicolon', () => {
  it('splits multiple statements', () => {
    const slices = splitSqlBySemicolon('SELECT 1; SELECT 2');
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe('SELECT 1');
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('ignores semicolon inside single-quoted string', () => {
    const sql = "SELECT ';' ; SELECT 2";
    const slices = splitSqlBySemicolon(sql);
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe("SELECT ';'");
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('ignores semicolon in line comment', () => {
    const sql = 'SELECT 1 -- ; comment\n; SELECT 2';
    const slices = splitSqlBySemicolon(sql);
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe('SELECT 1 -- ; comment');
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('ignores semicolon in block comment', () => {
    const sql = 'SELECT 1 /* ; */ ; SELECT 2';
    const slices = splitSqlBySemicolon(sql);
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe('SELECT 1 /* ; */');
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('handles single statement without trailing semicolon', () => {
    const slices = splitSqlBySemicolon('SELECT 1');
    expect(slices.length).toBe(1);
    expect(slices[0].text).toBe('SELECT 1');
  });

  it('skips empty statements from double semicolon', () => {
    const slices = splitSqlBySemicolon('SELECT 1;; SELECT 2');
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe('SELECT 1');
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('handles dollar-quoted strings', () => {
    const sql = "SELECT $$a;b$$; SELECT 2";
    const slices = splitSqlBySemicolon(sql);
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe('SELECT $$a;b$$');
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('ignores semicolon in hash line comment', () => {
    const sql = 'SELECT 1 # ; not a split\n; SELECT 2';
    const slices = splitSqlBySemicolon(sql);
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe('SELECT 1 # ; not a split');
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('splits pivot statement before following select', () => {
    const sql = `with rank as (
  select 1
) pivot rank on month
using sum(c)
group by model # note
;

select distinct 2
;`;
    const slices = splitSqlBySemicolon(sql);
    expect(slices.length).toBe(2);
    expect(slices[0].text).toContain('pivot rank');
    expect(slices[0].text).toContain('# note');
    expect(slices[1].text).toBe('select distinct 2');
    const offset = sql.indexOf('# note');
    expect(findStatementAtOffset(sql, offset)?.text).toBe(slices[0].text);
  });
});

describe('findStatementAtOffset (lexer)', () => {
  it('finds second statement at cursor', () => {
    const sql = 'SELECT 1; SELECT 2';
    const offset = sql.indexOf('2');
    const slice = findStatementAtOffset(sql, offset);
    expect(slice?.text).toBe('SELECT 2');
  });

  it('finds first statement when cursor on same line after semicolon', () => {
    const sql = 'select 1;';
    const offset = sql.length - 1;
    expect(findStatementAtOffset(sql, offset)?.text).toBe('select 1');
  });

  it('finds first statement at end of line after semicolon before next line', () => {
    const sql = 'select 1;\nselect 2;';
    const offset = sql.indexOf(';') + 1;
    expect(findStatementAtOffset(sql, offset)?.text).toBe('select 1');
  });

  it('finds first statement when cursor in same-line whitespace after semicolon', () => {
    const sql = 'SELECT 1;   SELECT 2';
    const gap = sql.indexOf(';') + 1;
    const slice = findStatementAtOffset(sql, gap + 1);
    expect(slice?.text).toBe('SELECT 1');
  });

  it('finds next statement when cursor on blank line after semicolon', () => {
    const sql = 'select 1;\n\n\nselect 2;';
    const offset = sql.indexOf(';') + 2;
    const slice = findStatementAtOffset(sql, offset);
    expect(slice?.text).toBe('select 2');
  });

  it('finds second statement when cursor after gap with no prior stmt', () => {
    const sql = '   SELECT 2';
    const slice = findStatementAtOffset(sql, 2);
    expect(slice?.text).toBe('SELECT 2');
  });
});

describe('statementHighlightBounds', () => {
  const model = {
    getLineContent: (line: number) => {
      const lines = [
        'with a as (',
        '    select *',
        ')',
        'select short',
        'from a',
      ];
      return lines[line - 1] ?? '';
    },
    getPositionAt: (offset: number) => {
      const text = model
        .getLineContent(1)
        .concat(
          '\n',
          model.getLineContent(2),
          '\n',
          model.getLineContent(3),
          '\n',
          model.getLineContent(4),
          '\n',
          model.getLineContent(5),
        );
      let line = 1;
      let col = 1;
      for (let i = 0; i < offset && i < text.length; i++) {
        if (text[i] === '\n') {
          line += 1;
          col = 1;
        } else {
          col += 1;
        }
      }
      return { lineNumber: line, column: col };
    },
  };

  it('uses widest line width, not full editor width', () => {
    const slice = splitSqlBySemicolon(
      model
        .getLineContent(1)
        .concat(
          '\n',
          model.getLineContent(2),
          '\n',
          model.getLineContent(3),
          '\n',
          model.getLineContent(4),
          '\n',
          model.getLineContent(5),
        ),
    )[0];
    const bounds = statementHighlightBounds(model, slice);
    expect(bounds.startColumn).toBe(1);
    expect(bounds.endColumn).toBe('    select *'.length + 1);
    expect(bounds.endLineNumber).toBe(5);
  });
});

describe('splitSqlStatements with tree-sitter', () => {
  let parser: Parser;

  async function setup() {
    if (!parser) {
      const { Parser: _Parser, Language, Query: _Query } = await import(
        'web-tree-sitter'
      );
      await _Parser.init();
      const p = new _Parser();
      const wasmPath = path.resolve(
        process.cwd(),
        'node_modules/@l1xnan/tree-sitter-sql/tree-sitter-sql.wasm',
      );
      const lang = await Language.load(wasmPath);
      p.setLanguage(lang);
      (p as Parser).query = (source: string) => new _Query(lang, source);
      parser = p as Parser;
    }
    return parser;
  }

  it('splits via tree-sitter statement nodes', async () => {
    const p = await setup();
    const slices = splitSqlStatements('SELECT 1; SELECT 2', p);
    expect(slices.length).toBe(2);
    expect(slices[0].text).toBe('SELECT 1');
    expect(slices[1].text).toBe('SELECT 2');
  });

  it('finds current statement via tree-sitter', async () => {
    const p = await setup();
    const sql = 'SELECT 1; SELECT 2';
    const offset = sql.lastIndexOf('2');
    const slice = findStatementAtOffset(sql, offset, p);
    expect(slice?.text).toBe('SELECT 2');
  });

  it('falls back to lexer when tree-sitter truncates complex SQL', async () => {
    const p = await setup();
    const sql = `select
    *,
    case
        when metrics.score < 0.2
            and metrics.category = 'A'
        then 'B'
        else metrics.category
    end as category,
from read_parquet('/tmp/demo/示例数据-2026-v4.parquet')
;`;
    const offset = sql.indexOf('read_parquet');
    const slice = findStatementAtOffset(sql, offset, p);
    expect(slice?.text).toContain('read_parquet(');
    expect(slice?.text).toContain('示例数据');
    expect(slice?.text).toContain('.parquet');
  });

  it('includes outer from/group when cursor is in CTE with clause', async () => {
    const p = await setup();
    const sql = `with
    a as (
        select
            *,
            case
                when metrics.score < 0.2 and metrics.label = 'A'
                then 'B'
                else metrics.label
            end as label,
        from read_parquet('/tmp/demo/示例数据-2026-v4.parquet')
    )
select
    sum(kind = 'X' and label = 'Y') as col_a,
    sum(kind != 'X' and label = 'Z') as col_b,
    col_a / sum(kind = 'X') as rate_a,
    col_b / sum(kind != 'X') as rate_b,
from a
group by all
;`;
    const offset = sql.indexOf('rate_b');
    const slice = findStatementAtOffset(sql, offset, p);
    expect(slice?.text).toContain('from a');
    expect(slice?.text).toContain('group by all');
    expect(slice?.text).toContain('with');
  });

  it('does not merge pivot statement with following select when tree-sitter spans both', async () => {
    const p = await setup();
    const sql = `with rank as (
  select filename, count(*) as c
  from read_parquet('/tmp/example/*.parquet', union_by_name = true)
  where rank = 1
  group by all
  order by c desc
) pivot rank on month
using sum(c)
group by model # note
;


select distinct id, val, filename[-22:-17] as eval_month
from read_parquet('/tmp/example/*_error.parquet', union_by_name = True)
;`;
    const offset = sql.indexOf('# note');
    const slice = findStatementAtOffset(sql, offset, p);
    expect(slice?.text).toContain('pivot rank');
    expect(slice?.text).toContain('# note');
    expect(slice?.text).not.toContain('select distinct id');
  });
});

describe('statementGutterAnchors', () => {
  function positionAt(sql: string) {
    return (offset: number) => ({
      lineNumber: sql.slice(0, offset).split('\n').length,
    });
  }

  it('anchors each statement on the line its text starts', () => {
    const sql = 'SELECT 1;\n\n  SELECT 2';
    const anchors = statementGutterAnchors(
      splitSqlBySemicolon(sql),
      positionAt(sql),
    );
    expect(anchors.map((a) => a.lineNumber)).toEqual([1, 3]);
    expect(anchors.map((a) => a.slice.text)).toEqual(['SELECT 1', 'SELECT 2']);
  });

  it('keeps one anchor when two statements share a line', () => {
    const sql = 'SELECT 1; SELECT 2';
    const anchors = statementGutterAnchors(
      splitSqlBySemicolon(sql),
      positionAt(sql),
    );
    expect(anchors).toHaveLength(1);
    expect(anchors[0]?.lineNumber).toBe(1);
    expect(anchors[0]?.slice.text).toBe('SELECT 1');
  });
});
