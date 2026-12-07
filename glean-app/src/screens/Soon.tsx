import { AREAS } from "../nav";
import { PageHead, Empty } from "../kit";

/** Placeholder until a page is ported. Replace the entry in the module's index.tsx. */
export function Soon({ id }: { id: string }) {
  const [a, p] = id.split("/");
  const page = AREAS.find((x) => x.id === a)?.pages.find((x) => x.id === p);
  return <div className="page"><PageHead title={page?.label ?? id} subtitle={page?.subtitle} /><Empty title="Not ported yet">This page is still being moved to the new app.</Empty></div>;
}
