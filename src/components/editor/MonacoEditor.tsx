import { msg } from '@lingui/core/macro';
import { BeforeMount, Editor, EditorProps, OnMount } from '@monaco-editor/react';
import * as monaco from 'monaco-editor/editor';

import {
  ForwardedRef,
  forwardRef,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
} from 'react';

import type { Parser } from '@/ast';
import { getSqlParser } from '@/ast/parserSingleton';
import { CompleteMetaType } from '@/ast/analyze';
import { attachEditorViewState } from '@/components/editor/attachEditorViewState';
import { useRegister } from '@/components/editor/useRegister';
import { i18n } from '@/i18n';
import { cursorStateFromMonaco } from '@/lib/editorCursorFormat';
import {
  findStatementAtOffset,
  splitSqlBySemicolon,
  statementGutterAnchors,
  statementHighlightBounds,
  statementSliceToSourceRange,
} from '@/lib/sql/splitStatements';
import { DialectType } from '@/stores/dbList';
import { useEditorCursorStore } from '@/stores/editorCursor';
import { useEditorSqlErrorStore } from '@/stores/editorSqlError';
import {
  useCodeEditorMinimap,
  useCodeFontFamily,
  useCodeFontSize,
  useEditorTheme,
  useShowStatementRunIcons,
} from '@/stores/setting';

export interface EditorRef {
  getSelectionText: () => string | undefined;
  getValue: () => string | undefined;
  editor: () => OnMountParams[0] | null;
  formatDocument: () => Promise<void>;
  formatSelection: () => Promise<void>;
  hasSelection: () => boolean;
}

type OnMountParams = Parameters<OnMount>;

const MonacoEditor = forwardRef<
  EditorRef,
  EditorProps & {
    completeMeta?: CompleteMetaType;
    dialect?: DialectType;
    onRun: () => void;
    /** Run one statement from its gutter icon, ignoring selection and CTE preview. */
    onRunStatement?: (
      stmt: string,
      sourceRange: {
        startLineNumber: number;
        startColumn: number;
        endLineNumber: number;
        endColumn: number;
      },
    ) => void;
    /** When set, cursor/selection is published for the status bar. */
    editorId?: string;
    /** When false, the editor tab is hidden; used to save/restore scroll. */
    editorActive?: boolean;
    /** Highlight and run only the statement at the cursor (when no selection). */
    statementSplitEnabled?: boolean;
  }
>(function MonacoEditor(
  {
    completeMeta,
    dialect,
    editorId,
    editorActive = true,
    statementSplitEnabled = false,
    onRunStatement,
    ...props
  },
  ref: ForwardedRef<EditorRef>,
) {
  const { handleEditorDidMount, editorRef, instanceId } = useRegister({
    completeMeta,
    dialect,
  });
  const sqlParserRef = useRef<Parser | null>(null);
  const refreshStatementHighlightRef = useRef<(() => void) | null>(null);
  const viewStateHandleRef = useRef<ReturnType<
    typeof attachEditorViewState
  > | null>(null);
  const statementSplitEnabledRef = useRef(statementSplitEnabled);
  statementSplitEnabledRef.current = statementSplitEnabled;
  const showRunIcons = useShowStatementRunIcons();
  const showRunIconsRef = useRef(showRunIcons);
  showRunIconsRef.current = showRunIcons;
  const onRunStatementRef = useRef(onRunStatement);
  onRunStatementRef.current = onRunStatement;
  const refreshRunGlyphsRef = useRef<(() => void) | null>(null);
  const editorActiveRef = useRef(editorActive);
  editorActiveRef.current = editorActive;

  useEffect(() => {
    void getSqlParser().then((p) => {
      sqlParserRef.current = p;
      refreshStatementHighlightRef.current?.();
    });
  }, []);

  useEffect(() => {
    refreshStatementHighlightRef.current?.();
  }, [statementSplitEnabled]);

  useLayoutEffect(() => {
    viewStateHandleRef.current?.setActive(editorActive);
  }, [editorActive]);

  useEffect(() => {
    return () => {
      viewStateHandleRef.current?.dispose();
      viewStateHandleRef.current = null;
    };
  }, []);

  useEffect(() => {
    if (!editorId) {
      return;
    }
    return () => {
      useEditorCursorStore.getState().clear(editorId);
      useEditorSqlErrorStore.getState().clear(editorId);
    };
  }, [editorId]);

  // Apply / clear SQL run-error markers from backend sqlparser location.
  useEffect(() => {
    if (!editorId) {
      return;
    }
    const apply = (err: ReturnType<typeof useEditorSqlErrorStore.getState>['byEditor'][string] | undefined) => {
      const editor = editorRef.current;
      const model = editor?.getModel();
      if (!editor || !model) {
        return;
      }
      const owner = 'sql-run-error';
      if (!err) {
        monaco.editor.setModelMarkers(model, owner, []);
        return;
      }
      const line = Math.min(err.line, model.getLineCount());
      const maxCol = model.getLineMaxColumn(line);
      const col = Math.min(Math.max(1, err.column), maxCol);
      monaco.editor.setModelMarkers(model, owner, [
        {
          severity: monaco.MarkerSeverity.Error,
          message: err.message,
          startLineNumber: line,
          startColumn: col,
          endLineNumber: line,
          endColumn: maxCol,
        },
      ]);
      editor.revealLineInCenter(line);
      editor.setPosition({ lineNumber: line, column: col });
    };

    apply(useEditorSqlErrorStore.getState().byEditor[editorId]);
    return useEditorSqlErrorStore.subscribe((s, prev) => {
      if (s.byEditor[editorId] === prev.byEditor[editorId]) {
        return;
      }
      apply(s.byEditor[editorId]);
    });
  }, [editorId, editorRef]);

  const handleBeforeMount: BeforeMount = (_monaco) => {};

  const handleMount: OnMount = (editor, monaco) => {
    props.onMount?.(editor, monaco);
    handleEditorDidMount(editor, monaco);

    if (editorId) {
      viewStateHandleRef.current?.dispose();
      const handle = attachEditorViewState(
        editor,
        editorId,
        editorActiveRef.current,
      );
      viewStateHandleRef.current = handle;
      let raf = 0;
      const stmtDecorations = editor.createDecorationsCollection([]);
      const updateStatementHighlight = () => {
        if (!statementSplitEnabledRef.current) {
          stmtDecorations.clear();
          return;
        }
        const pos = editor.getPosition();
        const model = editor.getModel();
        if (!pos || !model) {
          stmtDecorations.clear();
          return;
        }
        const selection = editor.getSelection();
        if (selection && !selection.isEmpty()) {
          stmtDecorations.clear();
          return;
        }
        const sql = model.getValue();
        const offset = model.getOffsetAt(pos);
        const slice = findStatementAtOffset(
          sql,
          offset,
          sqlParserRef.current ?? undefined,
        );
        if (!slice?.text) {
          stmtDecorations.clear();
          return;
        }
        const bounds = statementHighlightBounds(model, slice);
        const decorations = [];
        for (
          let line = bounds.startLineNumber;
          line <= bounds.endLineNumber;
          line += 1
        ) {
          const classes = ['sql-current-statement'];
          if (line === bounds.startLineNumber) {
            classes.push('sql-current-statement-top');
          }
          if (line === bounds.endLineNumber) {
            classes.push('sql-current-statement-bottom');
          }
          decorations.push({
            range: new monaco.Range(
              line,
              bounds.startColumn,
              line,
              bounds.endColumn,
            ),
            options: {
              className: classes.join(' '),
              isWholeLine: false,
            },
          });
        }
        stmtDecorations.set(decorations);
      };
      refreshStatementHighlightRef.current = updateStatementHighlight;
      const publish = () => {
        const pos = editor.getPosition();
        if (!pos) {
          return;
        }
        const selection = editor.getSelection();
        const model = editor.getModel();
        const selectedText =
          selection && !selection.isEmpty() && model
            ? model.getValueInRange(selection)
            : undefined;
        useEditorCursorStore.getState().setCursor(
          editorId,
          cursorStateFromMonaco({
            lineNumber: pos.lineNumber,
            column: pos.column,
            selection,
            selectedText,
          }),
        );
        updateStatementHighlight();
      };
      const schedule = () => {
        if (raf) {
          cancelAnimationFrame(raf);
        }
        raf = requestAnimationFrame(() => {
          raf = 0;
          publish();
        });
      };
      publish();
      const d1 = editor.onDidChangeCursorPosition(schedule);
      const d2 = editor.onDidChangeCursorSelection(schedule);
      const d3 = editor.onDidChangeModelContent(schedule);
      editor.onDidDispose(() => {
        if (raf) {
          cancelAnimationFrame(raf);
        }
        d1.dispose();
        d2.dispose();
        d3.dispose();
        stmtDecorations.clear();
        refreshStatementHighlightRef.current = null;
        viewStateHandleRef.current?.dispose();
        viewStateHandleRef.current = null;
        useEditorCursorStore.getState().clear(editorId);
      });
    }

    const runGlyphs = editor.createDecorationsCollection([]);
    const runGlyphsByLine = new Map<
      number,
      ReturnType<typeof splitSqlBySemicolon>[number]
    >();
    let glyphRaf = 0;
    const updateRunGlyphs = () => {
      const model = editor.getModel();
      runGlyphsByLine.clear();
      if (!showRunIconsRef.current || !model) {
        runGlyphs.clear();
        return;
      }
      const sql = model.getValue();
      const anchors = statementGutterAnchors(splitSqlBySemicolon(sql), (offset) =>
        model.getPositionAt(offset),
      );
      const hover = i18n._(msg`Run`);
      runGlyphs.set(
        anchors.map((anchor) => {
          runGlyphsByLine.set(anchor.lineNumber, anchor.slice);
          return {
            range: new monaco.Range(anchor.lineNumber, 1, anchor.lineNumber, 1),
            options: {
              glyphMarginClassName: 'sql-run-glyph',
              glyphMarginHoverMessage: { value: hover },
              stickiness: monaco.editor.TrackedRangeStickiness.NeverGrowsWhenTypingAtEdges,
            },
          };
        }),
      );
    };
    const scheduleRunGlyphs = () => {
      if (glyphRaf) {
        cancelAnimationFrame(glyphRaf);
      }
      glyphRaf = requestAnimationFrame(() => {
        glyphRaf = 0;
        updateRunGlyphs();
      });
    };
    refreshRunGlyphsRef.current = updateRunGlyphs;
    updateRunGlyphs();
    const glyphContent = editor.onDidChangeModelContent(scheduleRunGlyphs);
    const glyphMouse = editor.onMouseDown((e) => {
      const targetEl = e.target.element;
      const hit =
        targetEl?.classList.contains('sql-run-glyph') ||
        !!targetEl?.closest('.sql-run-glyph');
      if (!hit) {
        return;
      }
      const line = e.target.position?.lineNumber ?? e.target.range?.startLineNumber;
      const slice = line ? runGlyphsByLine.get(line) : undefined;
      const model = editor.getModel();
      if (!slice || !model) {
        return;
      }
      e.event.preventDefault();
      e.event.stopPropagation();
      onRunStatementRef.current?.(
        slice.text,
        statementSliceToSourceRange(model, slice),
      );
    });
    editor.onDidDispose(() => {
      if (glyphRaf) {
        cancelAnimationFrame(glyphRaf);
      }
      glyphContent.dispose();
      glyphMouse.dispose();
      runGlyphs.clear();
      runGlyphsByLine.clear();
      if (refreshRunGlyphsRef.current === updateRunGlyphs) {
        refreshRunGlyphsRef.current = null;
      }
    });

    editor.addAction({
      id: `${instanceId.current}.run`,
      label: i18n._(msg`Run`),
      contextMenuGroupId: 'navigation',
      keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter],
      run: () => {
        props.onRun?.();
      },
    });

    editor.addAction({
      id: `${instanceId.current}.format`,
      label: i18n._(msg`Format SQL`),
      contextMenuGroupId: '1_modification',
      keybindings: [monaco.KeyMod.Shift | monaco.KeyMod.Alt | monaco.KeyCode.KeyF],
      run: (ed) => {
        void ed.getAction('editor.action.formatDocument')?.run();
      },
    });

    // Chord: Mod+K Mod+F — format selection (matches registry editor.formatSelection)
    editor.addAction({
      id: `${instanceId.current}.formatSelection`,
      label: i18n._(msg`Format Selection`),
      contextMenuGroupId: '1_modification',
      keybindings: [
        monaco.KeyMod.chord(
          monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyK,
          monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyF,
        ),
      ],
      run: (ed) => {
        void ed.getAction('editor.action.formatSelection')?.run();
      },
    });
  };

  useImperativeHandle(ref, () => ({
    editor: () => editorRef.current,

    getSelectionText: () => {
      const editor = editorRef.current;
      if (!editor) {
        return;
      }

      const selection = editor.getSelection();
      if (selection) {
        return editor.getModel()?.getValueInRange(selection);
      }
      return;
    },

    getValue: () => {
      return editorRef.current?.getValue();
    },

    hasSelection: () => {
      const editor = editorRef.current;
      const selection = editor?.getSelection();
      return !!selection && !selection.isEmpty();
    },

    formatDocument: async () => {
      await editorRef.current?.getAction('editor.action.formatDocument')?.run();
    },

    formatSelection: async () => {
      const editor = editorRef.current;
      if (!editor) {
        return;
      }
      const selection = editor.getSelection();
      if (!selection || selection.isEmpty()) {
        return;
      }
      await editor.getAction('editor.action.formatSelection')?.run();
    },
  }));

  const theme = useEditorTheme();
  const codeFontFamily = useCodeFontFamily();
  const codeFontSize = useCodeFontSize();
  const codeEditorMinimap = useCodeEditorMinimap();

  useEffect(() => {
    editorRef.current?.updateOptions({
      fontFamily: codeFontFamily,
      fontSize: codeFontSize,
      minimap: { enabled: codeEditorMinimap },
      glyphMargin: showRunIcons,
    });
    refreshRunGlyphsRef.current?.();
  }, [codeFontFamily, codeFontSize, codeEditorMinimap, showRunIcons, editorRef]);

  return (
    <Editor
      theme={theme}
      defaultLanguage="sql"
      language={props.language ?? 'sql'}
      height="100%"
      keepCurrentModel
      {...props}
      options={{
        automaticLayout: true,
        minimap: {
          enabled: codeEditorMinimap,
        },
        fontFamily: codeFontFamily,
        fontSize: codeFontSize,
        scrollbar: {
          vertical: 'auto',
          horizontal: 'auto',
          verticalScrollbarSize: 8,
          horizontalScrollbarSize: 8,
          useShadows: false,
          verticalHasArrows: false,
          horizontalHasArrows: false,
        },
        glyphMargin: showRunIcons,
        wordBasedSuggestions: 'off',
        ...props.options,
      }}
      beforeMount={handleBeforeMount}
      onMount={handleMount}
    />
  );
});

export default MonacoEditor;
