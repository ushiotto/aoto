import { signatureAtStart, tempoAtStart } from "../logic/timed";
import type { Project } from "../types";

/** アプリが送る形の、テンポと拍子。 */
export const sentTime = (project: Pick<Project, "tempo" | "transport">) => ({
  tempo: tempoAtStart(project),
  transport: { ...project.transport, time_signature: signatureAtStart(project) },
});
/** 拍子とテンポの変化は、ある曲でだけ届く。 */
export const sentChanges = ({ signatures = [], tempos = [] }: Partial<Pick<Project, "signatures" | "tempos">>) => ({
  ...(tempos.length > 0 && { tempos }),
  ...(signatures.length > 0 && { signatures }),
});
