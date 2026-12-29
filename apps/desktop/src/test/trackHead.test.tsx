// トラックの見出し: 名前の書き換えと、確認つきの削除。送られる Command をそのまま確かめる。
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import type { ComponentProps } from "react";
import { TrackHead } from "../components/TrackHead";
import { useTrackOrder } from "../hooks/useTrackDrag";
import { useTrackWork } from "../hooks/useTrackWork";
import type { Action } from "../logic/action";
import { bus, project, track, view } from "./fixtures";
import { Keys } from "./keys";

/** 並びは 1 本だけの見出し (並べ替えと複製は、src/test/trackPlaces.test.tsx)。 */
function Head(props: Omit<ComponentProps<typeof TrackHead>, "work">) {
  const alone = view({ project: project({ tracks: [track({ id: props.track.id })] }) });
  const { work } = useTrackWork(alone.project, useTrackOrder(alone, props.run), props.run);
  return <TrackHead {...props} work={work} />;
}

/** 2 番めのトラック "Drums" (ID 11) の見出しを描く。 */
function renderHead() {
  const run = vi.fn<(action: Action) => void>();
  render(
    <Keys>
      <Head track={track({ id: 11, name: "Drums" })} number={2} inside={[]} run={run} />
    </Keys>,
  );
  return { run, user: userEvent.setup() };
}

const confirmed = (id: number): Action => ({
  confirmed: { type: "track_remove", track: { id } },
  // oxlint-disable-next-line typescript/no-unsafe-assignment -- expect.any は any を返す
  changed: expect.any(Function),
});
const nameButton = () => screen.getByRole("button", { name: "Drums の名前を変える" });
const nameInput = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Drums の新しい名前" });
const confirmation = () => screen.getByRole("alertdialog", { name: "Drums を消しますか" });

test("shows the name, the number and the remove button", () => {
  renderHead();
  expect(nameButton().textContent).toBe("Drums");
  expect(screen.getByText("02")).toBeDefined();
  expect(screen.getByRole("button", { name: "Drums を消す" })).toBeDefined();
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("double-click opens the name for editing with the text selected, and Enter renames the track", async () => {
  const { run, user } = renderHead();
  await user.dblClick(nameButton());

  const input = nameInput();
  expect(document.activeElement).toBe(input);
  expect([input.value, input.selectionStart, input.selectionEnd]).toEqual(["Drums", 0, 5]);

  await user.keyboard("Kick 909{Enter}");
  expect(run).toHaveBeenCalledExactlyOnceWith({ type: "track_rename", track: { id: 11 }, name: "Kick 909" });
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("Enter and F2 on the focused name open it for editing; a single click does not", async () => {
  const { run, user } = renderHead();
  await user.click(nameButton());
  expect(screen.queryByRole("textbox")).toBeNull();

  await user.keyboard("{Enter}");
  await user.keyboard("Snare{Enter}");
  expect(run).toHaveBeenCalledExactlyOnceWith({ type: "track_rename", track: { id: 11 }, name: "Snare" });

  await user.click(nameButton());
  await user.keyboard("{F2}");
  expect(nameInput()).toBeDefined();
});

test("Escape cancels the rename and sends nothing", async () => {
  const { run, user } = renderHead();
  await user.dblClick(nameButton());
  await user.keyboard("Kick{Escape}");

  expect(run).not.toHaveBeenCalled();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(nameButton().textContent).toBe("Drums");
});

test("leaving the field cancels the rename", async () => {
  const { run, user } = renderHead();
  await user.dblClick(nameButton());
  await user.keyboard("Kick");
  await user.tab();

  expect(run).not.toHaveBeenCalled();
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("an empty name, a blank name and the same name are not sent", async () => {
  const { run, user } = renderHead();

  await user.dblClick(nameButton());
  await user.clear(nameInput());
  await user.keyboard("{Enter}");

  await user.dblClick(nameButton());
  await user.clear(nameInput());
  await user.keyboard("   {Enter}");

  await user.dblClick(nameButton());
  await user.keyboard("{Enter}");

  expect(run).not.toHaveBeenCalled();
  expect(nameButton().textContent).toBe("Drums");
});

test("Enter that confirms an input-method conversion does not commit", async () => {
  const { run, user } = renderHead();
  await user.dblClick(nameButton());
  nameInput().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", isComposing: true, bubbles: true }));

  expect(run).not.toHaveBeenCalled();
  expect(nameInput()).toBeDefined();
});

test("remove asks first; Yes removes the track", async () => {
  const { run, user } = renderHead();
  await user.click(screen.getByRole("button", { name: "Drums を消す" }));

  expect(run).not.toHaveBeenCalled();
  expect(within(confirmation()).getByText("Remove?")).toBeDefined();
  expect(document.activeElement).toBe(within(confirmation()).getByRole("button", { name: "No" }));

  await user.click(within(confirmation()).getByRole("button", { name: "Yes" }));
  expect(run).toHaveBeenCalledExactlyOnceWith(confirmed(11));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("removing a group says that its members go too, and how many", async () => {
  const run = vi.fn<(action: Action) => void>();
  render(
    <Keys>
      <Head
        track={bus("group", { id: 14, name: "Band" })}
        number={3}
        inside={[1, 2, 3, 4].map((id) => track({ id, name: `T${id}` }))}

        run={run}
      />
    </Keys>,
  );
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Band を消す" }));
  const asked = within(screen.getByRole("alertdialog", { name: "Band と、中の 4 本を消しますか" }));
  expect(asked.getByText("Remove with 4?")).toBeDefined();
  await user.click(asked.getByRole("button", { name: "Yes" }));
  expect(run).toHaveBeenCalledExactlyOnceWith(confirmed(14));
});

test("No and Escape keep the track", async () => {
  const { run, user } = renderHead();

  await user.click(screen.getByRole("button", { name: "Drums を消す" }));
  await user.click(within(confirmation()).getByRole("button", { name: "No" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Drums を消す" }));
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();

  await user.click(screen.getByRole("button", { name: "Drums を消す" }));
  await user.keyboard("{Enter}");
  expect(screen.queryByRole("alertdialog")).toBeNull();

  expect(run).not.toHaveBeenCalled();
  expect(nameButton()).toBeDefined();
});
