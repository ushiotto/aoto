import { signatureAtStart, tempoAtStart } from "../logic/timed";
import type { Project } from "../types";

/** アプリが送る形の、テンポと拍子。 */
export const sentTime = (project: Pick<Project, "tempo" | "transport">) => ({
  tempo: tempoAtStart(project),
  transport: { ...project.transport, time_signature: signatureAtStart(project) },
});
