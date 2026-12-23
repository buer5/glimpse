import type { CrudAction } from "../../shared/types";

/** What can be done to a thing, from harmless to final. Permissions and MCP tools are sorted by these. */
export const ACTIONS: { id: CrudAction; label: string }[] = [
  { id: "read", label: "查看" },
  { id: "create", label: "添加" },
  { id: "update", label: "修改" },
  { id: "delete", label: "删除" },
];
