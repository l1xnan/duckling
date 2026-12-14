import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.hoisted(() => {
  const memory = new Map<string, string>();
  const localStorage = {
    getItem: (k: string) => memory.get(k) ?? null,
    setItem: (k: string, v: string) => {
      memory.set(k, v);
    },
    removeItem: (k: string) => {
      memory.delete(k);
    },
    clear: () => {
      memory.clear();
    },
    key: () => null as string | null,
    get length() {
      return memory.size;
    },
  };
  Object.defineProperty(globalThis, 'localStorage', {
    value: localStorage,
    configurable: true,
    writable: true,
  });
});

import { clearEditorBaseline, peekEditorBaseline } from '@/lib/editorBaseline';
import {
  dragGhostWindowUrl,
  isDragGhostSearch,
  isPopoutSearch,
  popoutOpenerFromSearch,
  popoutTabIdFromSearch,
  popoutWindowLabel,
  popoutWindowUrl,
} from '@/lib/popoutLocation';
import { adoptTabBundle, captureTabBundle } from '@/lib/popoutState';
import { atomStore } from '@/stores';
import { docsAtom } from '@/stores/app';
import { useEditorDirtyStore } from '@/stores/editorDirty';
import { useEditorViewStateStore } from '@/stores/editorViewState';
import { useQuerySessionStore } from '@/stores/querySession';
import { useTabsStore, type TabContextType } from '@/stores/tabs';

function editorTab(id: string): TabContextType {
  return {
    id,
    dbId: 'db1',
    type: 'editor',
    displayName: 'Query',
    path: 'C:/sql/notes.sql',
  };
}

describe('popout window location', () => {
  it('reads the popout query', () => {
    expect(isPopoutSearch('')).toBe(false);
    expect(isPopoutSearch('?popout=abc')).toBe(true);
    expect(popoutTabIdFromSearch('?popout=tab%2Fid')).toBe('tab/id');
    expect(popoutTabIdFromSearch('?other=1')).toBeNull();
  });

  it('builds a safe window label and app url', () => {
    expect(popoutWindowLabel('abc_DEF-1')).toBe('popout-abc_DEF-1');
    expect(popoutWindowLabel('a b')).toBe('popout-a_b');
    expect(popoutWindowUrl('a b')).toBe('index.html?popout=a%20b');
    expect(popoutWindowUrl('id', 'popout-id')).toBe(
      'index.html?popout=id&from=popout-id',
    );
    expect(popoutOpenerFromSearch('?popout=id&from=main')).toBe('main');
    expect(isDragGhostSearch('?dragGhost=1&name=Query')).toBe(true);
    expect(isDragGhostSearch('?popout=id')).toBe(false);
    expect(dragGhostWindowUrl('a b')).toBe('index.html?dragGhost=1&name=a%20b');
  });
});

describe('popout tab bundle', () => {
  beforeEach(() => {
    const leaf = {
      type: 'leaf' as const,
      id: 'pane-root',
      tabIds: [] as string[],
      activeId: null as string | null,
    };
    useTabsStore.setState({
      ids: [],
      tabs: {},
      currentId: null,
      layout: leaf,
      focusedPaneId: leaf.id,
    });
    useQuerySessionStore.setState({ byEditor: {} });
    useEditorViewStateStore.setState({ byEditor: {} });
    useEditorDirtyStore.setState({ dirty: {} });
    atomStore.set(docsAtom, {});
    clearEditorBaseline('e1');
  });

  it('captures editor text, cursor, and dirty baseline', () => {
    const tab = editorTab('e1');
    useTabsStore.getState().append(tab);
    atomStore.set(docsAtom, { e1: 'select 1' });
    useEditorViewStateStore.getState().setViewState('e1', {
      scrollLeft: 0,
      firstLine: 2,
      firstColumn: 1,
      firstPositionDeltaTop: 0,
      cursorLine: 4,
      cursorColumn: 2,
      selectionStartLine: 4,
      selectionStartColumn: 2,
      inSelectionMode: false,
    });
    useEditorDirtyStore.getState().setDirty('e1', true);
    useQuerySessionStore.getState().appendChild('e1', {
      id: 'q1',
      type: 'query',
      displayName: 'result',
      dbId: 'db1',
      tableId: '',
      page: 1,
      perPage: 100,
      total: 0,
      elapsed: 0,
      hiddenColumns: {},
      direction: 'horizontal',
      cross: false,
      stmt: 'select 1',
    });

    const bundle = captureTabBundle(tab);
    expect(bundle.doc).toBe('select 1');
    expect(bundle.viewState?.cursorLine).toBe(4);
    expect(bundle.dirty).toBe(true);
    expect(bundle.session?.order).toEqual(['q1']);

    useTabsStore.getState().remove('e1', true);
    useQuerySessionStore.getState().clearEditor('e1');
    useEditorViewStateStore.getState().clear('e1');
    useEditorDirtyStore.getState().clear('e1');
    atomStore.set(docsAtom, {});

    adoptTabBundle({
      ...bundle,
      savedBaseline: 'select 0',
    });

    const restored = useTabsStore.getState();
    expect(restored.ids).toEqual(['e1']);
    expect(restored.currentId).toBe('e1');
    expect(atomStore.get(docsAtom).e1).toBe('select 1');
    expect(useEditorViewStateStore.getState().byEditor.e1?.cursorLine).toBe(4);
    expect(useEditorDirtyStore.getState().dirty.e1).toBe(true);
    expect(useQuerySessionStore.getState().byEditor.e1?.order).toEqual(['q1']);
    expect(peekEditorBaseline('e1')).toBe('select 0');
  });

  it('inserts an adopted tab before the existing ones', () => {
    useTabsStore.getState().append(editorTab('a'));
    useTabsStore.getState().append(editorTab('b'));
    adoptTabBundle({ tab: editorTab('c') }, { index: 0, paneId: 'pane-root' });
    expect(useTabsStore.getState().ids).toEqual(['c', 'a', 'b']);
    adoptTabBundle({ tab: editorTab('d') });
    expect(useTabsStore.getState().ids).toEqual(['c', 'a', 'b', 'd']);
  });
});
