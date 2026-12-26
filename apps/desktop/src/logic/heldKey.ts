// 押したままのキー。Enter と Space は、フォーカスのあるボタンを押す: Enter は押しているあいだ繰り返し、Space は離したときに。
// そのあいだに、同じところのボタンの操作が替わったり、フォーカスが別のボタンに移ったりしたら、続きは効かせない。
// 新しい操作は、キーを押し直したときだけ。

/** ボタンの上で押し下げたキー。 */
export interface PressedOn<Button> {
  key: string;
  button: Button;
  /** ボタンの操作 (`data-operation`)。 */
  operation: string | undefined;
}

/** ボタンを押すキーか。 */
export const pressesButtons = (key: string): boolean => key === "Enter" || key === " ";

/** いまキーの下にあるボタンと操作が、押し下げたとき (`held`。知らなければ null) のものと違うか。 */
export const isAnother = <Button>(held: PressedOn<Button> | null, now: PressedOn<Button>): boolean =>
  held === null || held.key !== now.key || held.button !== now.button || held.operation !== now.operation;
