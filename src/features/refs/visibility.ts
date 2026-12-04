export interface RefVisibility {
  hidden: ReadonlySet<string>;
  solo: string | null;
}

export const allRefs: RefVisibility = { hidden: new Set(), solo: null };

export function visibleGraphRefs<T extends { id: string }>(
  refs: readonly T[],
  visibility: RefVisibility,
): T[] {
  const solo = visibility.solo;
  if (solo && refs.some(({ id }) => id === solo)) {
    return refs.filter(({ id }) => id === solo);
  }
  return refs.filter(({ id }) => !visibility.hidden.has(id));
}
