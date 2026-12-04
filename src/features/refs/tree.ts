import type { Reference } from "../../shared/ipc";
export interface RefNode {
  id: string;
  label: string;
  count: number;
  children: RefNode[];
  reference?: Reference;
}
/** Maps avoid prototype-key collisions; depth is bounded for untrusted ref names. */
export function referenceTree(
  references: Reference[],
  query: string,
): RefNode[] {
  type Group = {
    id: string;
    label: string;
    children: Map<string, Group>;
    leaves: RefNode[];
  };
  const root: Group = { id: "", label: "", children: new Map(), leaves: [] };
  const search = query.trim().toLocaleLowerCase();
  for (const reference of references) {
    if (
      search &&
      !`${reference.displayName} ${reference.name} ${reference.oid ?? ""}`
        .toLocaleLowerCase()
        .includes(search)
    )
      continue;
    const parts = reference.displayName.split("/");
    const groups = parts.slice(0, Math.min(parts.length - 1, 24));
    const label = parts.slice(groups.length).join("/");
    let parent = root;
    for (const part of groups) {
      let group = parent.children.get(part);
      if (!group) {
        group = {
          id: `${parent.id}/${part}`,
          label: part,
          children: new Map(),
          leaves: [],
        };
        parent.children.set(part, group);
      }
      parent = group;
    }
    parent.leaves.push({
      id: reference.id,
      label,
      count: 1,
      children: [],
      reference,
    });
  }
  const finish = (group: Group): RefNode[] => [
    ...[...group.children.values()]
      .sort((a, b) =>
        a.label.localeCompare(b.label, undefined, { numeric: true }),
      )
      .map((child) => {
        const children = finish(child);
        return {
          id: child.id,
          label: child.label,
          count: children.reduce((total, child) => total + child.count, 0),
          children,
        };
      }),
    ...group.leaves.sort((a, b) =>
      a.label.localeCompare(b.label, undefined, { numeric: true }),
    ),
  ];
  return finish(root);
}
