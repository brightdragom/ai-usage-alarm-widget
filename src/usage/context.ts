import { createContext, use } from "react";
import type { Source } from "./source";

export const SourceContext = createContext<Source | null>(null);

export function useSource(): Source {
  const source = use(SourceContext);
  if (!source) throw new Error("SourceContext가 필요합니다.");
  return source;
}
