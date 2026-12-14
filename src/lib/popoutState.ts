import { atomStore } from '@/stores';
import { docsAtom } from '@/stores/app';
import { peekEditorBaseline, setEditorBaseline } from '@/lib/editorBaseline';
import type { EditorViewStateSnapshot } from '@/lib/editorViewState';
import { useEditorDirtyStore } from '@/stores/editorDirty';
import { useEditorViewStateStore } from '@/stores/editorViewState';
import {
  useQuerySessionStore,
  type EditorSession,
} from '@/stores/querySession';
import { findLeaf, findLeafByTab } from '@/stores/tabLayout';
import {
  useTabsStore,
  type QueryContextType,
  type TabContextType,
} from '@/stores/tabs';

export type AdoptPlace = {
  paneId?: string;
  /** Insert-before index in the destination pane. Omit to append. */
  index?: number;
};

export type PopoutSessionSnapshot = {
  activeKey?: string;
  order: string[];
  byId: Record<string, QueryContextType>;
};

export type PopoutTabBundle = {
  tab: TabContextType;
  doc?: string;
  viewState?: EditorViewStateSnapshot;
  session?: PopoutSessionSnapshot;
  dirty?: boolean;
  savedBaseline?: string;
};

function snapshot<T>(value: T): T {
  try {
    return JSON.parse(JSON.stringify(value)) as T;
  } catch {
    return value;
  }
}

function sessionSnapshot(
  session: EditorSession | undefined,
): PopoutSessionSnapshot | undefined {
  if (!session || session.order.length === 0) {
    return undefined;
  }
  return snapshot({
    activeKey: session.activeKey,
    order: session.order,
    byId: session.byId,
  });
}

export function captureTabBundle(tab: TabContextType): PopoutTabBundle {
  const latest = useTabsStore.getState().tabs[tab.id] ?? tab;
  const bundle: PopoutTabBundle = { tab: snapshot(latest) };
  if (latest.type !== 'editor') {
    return bundle;
  }
  const doc = atomStore.get(docsAtom)[latest.id];
  if (doc != null) {
    bundle.doc = doc;
  }
  const viewState = useEditorViewStateStore.getState().byEditor[latest.id];
  if (viewState) {
    bundle.viewState = snapshot(viewState);
  }
  bundle.session = sessionSnapshot(
    useQuerySessionStore.getState().byEditor[latest.id],
  );
  if (useEditorDirtyStore.getState().dirty[latest.id]) {
    bundle.dirty = true;
  }
  const baseline = peekEditorBaseline(latest.id);
  if (baseline != null) {
    bundle.savedBaseline = baseline;
  }
  return bundle;
}

export function capturePopoutBundles(): PopoutTabBundle[] {
  const state = useTabsStore.getState();
  return state.ids
    .map((id) => state.tabs[id])
    .filter((tab): tab is TabContextType => tab != null)
    .map((tab) => captureTabBundle(tab));
}

export function adoptTabBundle(bundle: PopoutTabBundle, place?: AdoptPlace) {
  const tab = bundle.tab;
  if (bundle.savedBaseline != null) {
    setEditorBaseline(tab.id, bundle.savedBaseline);
  }
  if (bundle.doc != null) {
    const docs = atomStore.get(docsAtom);
    atomStore.set(docsAtom, { ...docs, [tab.id]: bundle.doc });
  }
  if (bundle.viewState) {
    useEditorViewStateStore.getState().setViewState(tab.id, bundle.viewState);
  }
  if (bundle.dirty) {
    useEditorDirtyStore.getState().setDirty(tab.id, true);
  } else {
    useEditorDirtyStore.getState().clear(tab.id);
  }
  if (bundle.session) {
    const children = bundle.session.order
      .map((id) => bundle.session?.byId[id])
      .filter((child): child is QueryContextType => child != null);
    useQuerySessionStore.getState().setChildren(tab.id, children);
    useQuerySessionStore
      .getState()
      .setActiveKey(tab.id, bundle.session.activeKey);
  }
  const state = useTabsStore.getState();
  if (place?.paneId && findLeaf(state.layout, place.paneId)) {
    state.focusPane(place.paneId);
  }
  const next = useTabsStore.getState();
  if (next.ids.includes(tab.id) || next.tabs[tab.id]) {
    next.update(tab);
  } else {
    next.append(tab);
  }
  if (place && typeof place.index === 'number') {
    const layout = useTabsStore.getState().layout;
    const leaf = findLeafByTab(layout, tab.id);
    const paneId =
      place.paneId && findLeaf(layout, place.paneId) ? place.paneId : leaf?.id;
    if (paneId) {
      useTabsStore.getState().moveTab(tab.id, paneId, place.index);
    }
  }
  useTabsStore.getState().active(tab.id);
}
