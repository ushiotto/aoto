# プロジェクトファイルの見本

`vN-<名前>.aoto` は、版 N の aoto が実際に保存したファイル。`tests/format.rs` が、すべての見本について
「読める・いまの版に上げた結果がいつも同じ・検査を通る・保存し直しても同じ」を確かめる。
同じ `<名前>` の見本は、どの版から読んでも同じ `Session` にならなければいけない。

**一度コミットした見本は書き換えない。** 古い版の aoto はもう手元にないので、作り直せない。

| 見本 | 作り方 |
| --- | --- |
| `v0-early.aoto` | #2 (`adcf4dc`) の `aoto` で `early.sh` を実行。音作りの項目 (`instrument` など) がまだない頃の形。Undo 14 (うち 1 つは起動)、Redo 2 |
| `v0-history.aoto` | 封筒を入れる直前 (`0285773`) の `aoto` で `history.sh` を実行。Undo 33 (うち 1 つは起動)、Redo 2 |
| `v1-early.aoto` / `v1-history.aoto` | 版 1 にした最初の `aoto` で、同じスクリプトを実行 |
| `v2-early.aoto` / `v2-history.aoto` | 版 2 (ID と revision) にした最初の `aoto` で、同じスクリプトを実行。版 0・1 の見本を上げた結果が、これと ID まで一致する |
| `v3-early.aoto` / `v3-history.aoto` | 版 3 (再生の状態をファイルから外した) にした最初の `aoto` で、同じスクリプトを実行。Undo 13 / 32、Redo 2 |
| `v4-early.aoto` / `v4-history.aoto` | 版 4 (履歴を、プロジェクトの写しから変更の並びにした) にした最初の `aoto` で、同じスクリプトを実行。版 3 までの見本を上げた結果が、これと位置の番号まで一致する。大きさは版 3 の 8.1 KB / 33 KB に対して 4.2 KB / 10 KB |

| `v5-early.aoto` / `v5-history.aoto` | 版 5 (トラックの音作りの項目を、デバイスチェーンにした) にした最初の `aoto` で、同じスクリプトを実行 (音作りの行は `device-set-param` になった。下)。版 4 までの見本を上げた結果は、これと ID の振り方だけが違う |
| `v6-early.aoto` / `v6-history.aoto` | 版 6 (トラックのストリップとマスターを足した) にした最初の `aoto` で、版 5 と同じスクリプトを実行。版 5 の見本を上げた結果が、これと ID まで一致する |
| `v6-mixer.aoto` | 同じ `aoto` で `mixer.sh` を実行。ストリップとマスターの値と、そのすべての種類の変更 (Undo・Redo の両方) が入っている |
| `v7-early.aoto` / `v7-history.aoto` / `v7-mixer.aoto` | 版 7 (プロジェクトに、トランスポートの設定を足した) にした最初の `aoto` で、同じスクリプトを実行。版 6 の見本を読んで保存し直すと、これと 1 バイトも違わない (`tests/transport.rs`) |
| `v7-transport.aoto` | 同じ `aoto` で `transport.sh` を実行。拍子・ループ・パンチ・メトロノーム・カウントインを変えた履歴を持つ (Undo 15、Redo 2)。版 7 より前には、この見本はない |
| `v8-early.aoto` / `v8-history.aoto` / `v8-mixer.aoto` / `v8-transport.aoto` | 版 8 (デバイスの種類に、EQ とサチュレーターを足した) にした最初の `aoto` で、版 7 と同じスクリプトを実行。中身は、版の番号のほかは版 7 と同じ |
| `v8-devices.aoto` | 同じ `aoto` で `devices.sh` を実行。EQ とサチュレーターが、いまのチェーンにも、履歴 (足す・消す・値・バイパス・トラックごと消す。Undo・Redo の両方) にも入っている。版 8 より前には、この見本はない |
| `v9-early.aoto` / `v9-history.aoto` / `v9-mixer.aoto` / `v9-transport.aoto` / `v9-devices.aoto` | 版 9 (プロジェクトとクリップに、起動の設定を足した) にした最初の `aoto` で、同じスクリプトを実行。版 8 の見本を読んで保存し直すと、これと 1 バイトも違わない (`tests/launch.rs`) |
| `v9-launch.aoto` | 同じ `aoto` で `launch.sh` を実行。曲とクリップの起動の設定を変えた履歴を持つ (Redo 2) |
| `v10-early.aoto` / `v10-history.aoto` / `v10-mixer.aoto` / `v10-transport.aoto` / `v10-devices.aoto` / `v10-launch.aoto` | 版 10 (プロジェクトが、音声ファイルの表 `assets` を持てる) にした最初の `aoto` で、同じスクリプトを実行。版 9 の見本とは、版の番号しか違わない (`tests/assets.rs`) |
| `v10-assets.aoto` | 同じ `aoto` で `assets.sh` を実行。音声ファイルの参照と、その変更 3 種類 (足す・替える・消す) が、Undo と Redo の両方に入っている。参照だけなので、開くとどのファイルもない |
| `v11-early.aoto` / `v11-history.aoto` / `v11-mixer.aoto` / `v11-transport.aoto` / `v11-devices.aoto` / `v11-launch.aoto` / `v11-assets.aoto` | 版 11 (トラックに、役割・出力の先・センドを足した) にした最初の `aoto` で、同じスクリプトを実行。版 10 の見本を読んで保存し直すと、これと 1 バイトも違わない (`tests/routing.rs`) |
| `v11-routing.aoto` | 同じ `aoto` で `routing.sh` を実行。リターン 2 つと入れ子のグループ、センド (前から・あとから)、その履歴を持つ (Redo 2) |
| `v12-early.aoto` / `v12-history.aoto` / `v12-mixer.aoto` / `v12-transport.aoto` / `v12-devices.aoto` / `v12-launch.aoto` / `v12-assets.aoto` / `v12-routing.aoto` | 版 12 (クリップの起動の設定が、フォローアクションを持てる) にした最初の `aoto` で、同じスクリプトを実行。版 11 の見本とは、版の番号しか違わない (`tests/follow.rs`) |
| `v12-follow.aoto` | 同じ `aoto` で `follow.sh` を実行。フォローアクションを付ける・替える・外す・名指ししたクリップを消す変更が、Undo と Redo に入っている |
| `v13-early.aoto` / `v13-history.aoto` / `v13-mixer.aoto` / `v13-transport.aoto` / `v13-devices.aoto` / `v13-launch.aoto` / `v13-assets.aoto` / `v13-routing.aoto` / `v13-follow.aoto` | 版 13 (音源のデバイスに、サンプラーの設定を足した) にした最初の `aoto` で、同じスクリプトを実行。版 12 の見本との違いは、版の番号と、どの音源にも入る既定の設定だけ (`tests/sampler.rs`) |
| `v13-sampler.aoto` | 同じ `aoto` で `sampler.sh` を実行。サンプルを選ぶ・替える・外す、設定を変える、使っているトラックごと消す変更が、Undo と Redo に入っている。参照だけなので、開くとどの音声ファイルもない |
| `v14-early.aoto` / `v14-history.aoto` / `v14-mixer.aoto` / `v14-transport.aoto` / `v14-devices.aoto` / `v14-launch.aoto` / `v14-assets.aoto` / `v14-routing.aoto` / `v14-follow.aoto` / `v14-sampler.aoto` | 版 14 (デバイスの種類に、ディレイとリバーブを足した) にした最初の `aoto` で、同じスクリプトを実行。版 13 の見本とは、版の番号しか違わない (`tests/new_kinds.rs`) |
| `v14-echoes.aoto` | 同じ `aoto` で `echoes.sh` を実行。ディレイとリバーブが、いまのチェーンにも、履歴 (足す・消す・値・バイパス・トラックごと消す。Undo・Redo の両方) にも入っている。版 14 より前には、この見本はない |
| `v15-early.aoto` / `v15-history.aoto` / `v15-mixer.aoto` / `v15-transport.aoto` / `v15-devices.aoto` / `v15-launch.aoto` / `v15-assets.aoto` / `v15-routing.aoto` / `v15-follow.aoto` / `v15-sampler.aoto` / `v15-echoes.aoto` | 版 15 (デバイスの種類に、コンプレッサーとリミッターを足した) にした最初の `aoto` で、同じスクリプトを実行。版 14 の見本とは、版の番号しか違わない (`tests/new_kinds.rs`) |
| `v15-dynamics.aoto` | 同じ `aoto` で `dynamics.sh` を実行。コンプレッサーとリミッターと、ほかのトラックの鍵が、いまのチェーンにも、履歴 (足す・消す・鍵を替える・鍵のトラックごと消す。Undo・Redo の両方) にも入っている。版 15 より前には、この見本はない |
| `v16-early.aoto` / `v16-history.aoto` / `v16-mixer.aoto` / `v16-transport.aoto` / `v16-devices.aoto` / `v16-launch.aoto` / `v16-assets.aoto` / `v16-routing.aoto` / `v16-follow.aoto` / `v16-sampler.aoto` / `v16-echoes.aoto` / `v16-dynamics.aoto` | 版 16 (プロジェクトが、MIDI の割り当ての表 `mappings` を持てる) にした最初の `aoto` で、同じスクリプトを実行。版 15 の見本とは、版の番号しか違わない (`tests/mapping.rs`) |
| `v16-mapping.aoto` | 同じ `aoto` で `mapping.sh` を実行。値と操作の割り当てと、足す・範囲を変える・出どころを替える・消す・指す先ごと消える変更が、Undo と Redo に入っている。版 16 より前には、この見本はない |
| `v17-early.aoto` / `v17-history.aoto` / `v17-mixer.aoto` / `v17-transport.aoto` / `v17-devices.aoto` / `v17-launch.aoto` / `v17-assets.aoto` / `v17-routing.aoto` / `v17-follow.aoto` / `v17-sampler.aoto` / `v17-echoes.aoto` / `v17-dynamics.aoto` / `v17-mapping.aoto` | 版 17 (クリップの中身に、オーディオを足した) にした最初の `aoto` で、同じスクリプトを実行。版 16 の見本とは、版の番号しか違わない (`tests/audio_clips.rs`) |
| `v17-clips.aoto` | 同じ `aoto` で `clips.sh` を実行。オーディオのトラックとクリップが、いまの状態にも、履歴 (置く・区間・始まり・ループ・値・消す・トラックごと消す。Undo・Redo の両方) にも入っている。参照だけなので、開くとどの音声ファイルもない。版 17 より前には、この見本はない |
| `v18-early.aoto` / `v18-history.aoto` / `v18-mixer.aoto` / `v18-transport.aoto` / `v18-devices.aoto` / `v18-launch.aoto` / `v18-assets.aoto` / `v18-routing.aoto` / `v18-follow.aoto` / `v18-sampler.aoto` / `v18-echoes.aoto` / `v18-dynamics.aoto` / `v18-mapping.aoto` / `v18-clips.aoto` | 版 18 (マスターが、デバイスのチェーン `devices` を持つ) にした最初の `aoto` で、同じスクリプトを実行。版 17 の見本とは、版の番号と、マスターの空の `devices` しか違わない (`tests/master.rs`) |
| `v18-master.aoto` | 同じ `aoto` で `master.sh` を実行。マスターのコンプレッサー (トラックが鍵)・EQ・リミッターと、それを指す MIDI の割り当て、マスターのデバイスを足す・消す・動かす変更が、いまのチェーンにも、Undo と Redo にも入っている。版 18 より前には、この見本はない |
| `v19-early.aoto` / `v19-history.aoto` / `v19-mixer.aoto` / `v19-transport.aoto` / `v19-devices.aoto` / `v19-launch.aoto` / `v19-assets.aoto` / `v19-routing.aoto` / `v19-follow.aoto` / `v19-sampler.aoto` / `v19-echoes.aoto` / `v19-dynamics.aoto` / `v19-mapping.aoto` / `v19-clips.aoto` / `v19-master.aoto` | 版 19 (1 つの編集の中で、クリップが別のトラックへ移れる) にした最初の `aoto` で、同じスクリプトを実行。版 18 の見本とは、版の番号しか違わない (`tests/clip_moves.rs`) |
| `v19-moves.aoto` | 同じ `aoto` で `moves.sh` を実行。ノートとオーディオのクリップを移す・写す・複製する変更 (別のトラックへ移すものも) が、Undo と Redo に入っている。版 19 より前には、この見本はない |
| `v20-early.aoto` / `v20-history.aoto` / `v20-mixer.aoto` / `v20-transport.aoto` / `v20-devices.aoto` / `v20-launch.aoto` / `v20-assets.aoto` / `v20-routing.aoto` / `v20-follow.aoto` / `v20-sampler.aoto` / `v20-echoes.aoto` / `v20-dynamics.aoto` / `v20-mapping.aoto` / `v20-clips.aoto` / `v20-master.aoto` / `v20-moves.aoto` | 版 20 (デバイスの種類に、スケールとコードとアルペジエーターを足した) にした最初の `aoto` で、同じスクリプトを実行。版 19 の見本とは、版の番号しか違わない (`tests/new_kinds.rs`) |
| `v20-notes.aoto` | 同じ `aoto` で `notes.sh` を実行。ノートを加工するデバイスが、いまのチェーンにも、履歴 (足す・消す・値・動かす・バイパス・トラックごと消す。Undo・Redo の両方) にも入っている。版 20 より前には、この見本はない |
| `v21-early.aoto` / `v21-history.aoto` / `v21-mixer.aoto` / `v21-transport.aoto` / `v21-devices.aoto` / `v21-launch.aoto` / `v21-assets.aoto` / `v21-routing.aoto` / `v21-follow.aoto` / `v21-sampler.aoto` / `v21-echoes.aoto` / `v21-dynamics.aoto` / `v21-mapping.aoto` / `v21-clips.aoto` / `v21-master.aoto` / `v21-moves.aoto` / `v21-notes.aoto` | 版 21 (オーディオトラックを、録音待ちにできる) にした最初の `aoto` で、同じスクリプトを実行。版 20 の見本とは、版の番号しか違わない (`tests/arm.rs`) |
| `v21-arm.aoto` | 同じ `aoto` で `arm.sh` を実行。アームしたオーディオトラックが、いまの状態にも、Undo と Redo (アームする・外す・トラックごと消す) にも入っている。版 21 より前には、この見本はない |
| `v22-early.aoto` / `v22-history.aoto` / `v22-mixer.aoto` / `v22-transport.aoto` / `v22-devices.aoto` / `v22-launch.aoto` / `v22-assets.aoto` / `v22-routing.aoto` / `v22-follow.aoto` / `v22-sampler.aoto` / `v22-echoes.aoto` / `v22-dynamics.aoto` / `v22-mapping.aoto` / `v22-clips.aoto` / `v22-master.aoto` / `v22-moves.aoto` / `v22-notes.aoto` / `v22-arm.aoto` | 版 22 (クリップがエンベロープを持てる) にした最初の `aoto` で、同じスクリプトを実行。版 21 の見本とは、版の番号しか違わない (`tests/envelopes.rs`) |
| `v22-envelopes.aoto` | 同じ `aoto` で `envelopes.sh` を実行。エンベロープが、いまのクリップにも、履歴 (置く・点を足す・動かす・消す・丸ごと消す、先のデバイス・センド・トラックごと消す。Undo・Redo の両方) にも入っている。版 22 より前には、この見本はない |
| `v23-early.aoto` / `v23-history.aoto` / `v23-mixer.aoto` / `v23-transport.aoto` / `v23-devices.aoto` / `v23-launch.aoto` / `v23-assets.aoto` / `v23-routing.aoto` / `v23-follow.aoto` / `v23-sampler.aoto` / `v23-echoes.aoto` / `v23-dynamics.aoto` / `v23-mapping.aoto` / `v23-clips.aoto` / `v23-master.aoto` / `v23-moves.aoto` / `v23-notes.aoto` / `v23-arm.aoto` / `v23-envelopes.aoto` | 版 23 (トラックのストリップに、入力の音を聞くか `monitor` を足した) にした最初の `aoto` で、同じスクリプトを実行。版 22 の見本とは、版の番号と、どのストリップにも入る `"monitor": "off"` しか違わない (`tests/monitor.rs`) |
| `v23-monitor.aoto` | 同じ `aoto` で `monitor.sh` を実行。入力の音を聞くことにしたオーディオトラックが、いまの状態にも、Undo と Redo (選ぶ・替える・やめる・トラックごと消す) にも入っている。版 23 より前には、この見本はない |
| `v24-early.aoto` / `v24-history.aoto` / `v24-mixer.aoto` / `v24-transport.aoto` / `v24-devices.aoto` / `v24-launch.aoto` / `v24-assets.aoto` / `v24-routing.aoto` / `v24-follow.aoto` / `v24-sampler.aoto` / `v24-echoes.aoto` / `v24-dynamics.aoto` / `v24-mapping.aoto` / `v24-clips.aoto` / `v24-master.aoto` / `v24-moves.aoto` / `v24-notes.aoto` / `v24-arm.aoto` / `v24-envelopes.aoto` / `v24-monitor.aoto` | 版 24 (オーディオクリップがワープを持てる) にした最初の `aoto` で、同じスクリプトを実行。版 23 の見本とは、版の番号しか違わない (`tests/warp.rs`) |
| `v24-warp.aoto` | 同じ `aoto` で `warp.sh` を実行。ワープが、いまのクリップにも、履歴 (もとのテンポを決める・小節から決める・倍と半分・マーカーを足す・動かす・消す・切る・トラックごと消す。Undo・Redo の両方) にも入っている。版 24 より前には、この見本はない |
| `v25-early.aoto` / `v25-history.aoto` / `v25-mixer.aoto` / `v25-transport.aoto` / `v25-devices.aoto` / `v25-launch.aoto` / `v25-assets.aoto` / `v25-routing.aoto` / `v25-follow.aoto` / `v25-sampler.aoto` / `v25-echoes.aoto` / `v25-dynamics.aoto` / `v25-mapping.aoto` / `v25-clips.aoto` / `v25-master.aoto` / `v25-moves.aoto` / `v25-notes.aoto` / `v25-arm.aoto` / `v25-envelopes.aoto` / `v25-monitor.aoto` / `v25-warp.aoto` | 版 25 (トラックが LFO を持てる) にした最初の `aoto` で、同じスクリプトを実行。版 24 の見本とは、版の番号しか違わない (`tests/lfos.rs`) |
| `v25-lfo.aoto` | 同じ `aoto` で `lfo.sh` を実行。LFO が、いまのトラックにも、履歴 (足す・形・速さ・ずれ・種・量・先をやめる・消す、先のデバイス・センドごと消す。Undo・Redo の両方) にも入っている。版 25 より前には、この見本はない |
| `v26-early.aoto` / `v26-history.aoto` / `v26-mixer.aoto` / `v26-transport.aoto` / `v26-devices.aoto` / `v26-launch.aoto` / `v26-assets.aoto` / `v26-routing.aoto` / `v26-follow.aoto` / `v26-sampler.aoto` / `v26-echoes.aoto` / `v26-dynamics.aoto` / `v26-mapping.aoto` / `v26-clips.aoto` / `v26-master.aoto` / `v26-moves.aoto` / `v26-notes.aoto` / `v26-arm.aoto` / `v26-envelopes.aoto` / `v26-monitor.aoto` / `v26-warp.aoto` / `v26-lfo.aoto` | 版 26 (コーラス) にした最初の `aoto` で、同じスクリプトを実行。版 25 の見本とは、版の番号しか違わない (`tests/new_kinds.rs`) |
| `v26-chorus.aoto` | 同じ `aoto` で `chorus.sh` を実行。コーラスが、いまのチェーンにも、履歴 (足す・消す・値・バイパス・動かす・トラックごと消す。Undo・Redo の両方) にも入っている。版 26 より前には、この見本はない |
| `v27-early.aoto` / `v27-history.aoto` / `v27-mixer.aoto` / `v27-transport.aoto` / `v27-devices.aoto` / `v27-launch.aoto` / `v27-assets.aoto` / `v27-routing.aoto` / `v27-follow.aoto` / `v27-sampler.aoto` / `v27-echoes.aoto` / `v27-dynamics.aoto` / `v27-mapping.aoto` / `v27-clips.aoto` / `v27-master.aoto` / `v27-moves.aoto` / `v27-notes.aoto` / `v27-arm.aoto` / `v27-envelopes.aoto` / `v27-monitor.aoto` / `v27-warp.aoto` / `v27-lfo.aoto` / `v27-chorus.aoto` | 版 27 (トラックが曲を持てる) にした最初の `aoto` で、同じスクリプトを実行。版 26 の見本とは、版の番号しか違わない (`tests/song.rs`) |
| `v27-song.aoto` | 同じ `aoto` で `song.sh` を実行。曲の配置が、いまのトラックにも、履歴 (置く・上書きで切る・割る・動かす・別のトラックへ・縮める・延ばす・分ける・消す、デバイスとトラックごと消す。Undo・Redo の両方) にも入っている。版 27 より前には、この見本はない |
| `v28-early.aoto` / `v28-history.aoto` / `v28-mixer.aoto` / `v28-transport.aoto` / `v28-devices.aoto` / `v28-launch.aoto` / `v28-assets.aoto` / `v28-routing.aoto` / `v28-follow.aoto` / `v28-sampler.aoto` / `v28-echoes.aoto` / `v28-dynamics.aoto` / `v28-mapping.aoto` / `v28-clips.aoto` / `v28-master.aoto` / `v28-moves.aoto` / `v28-notes.aoto` / `v28-arm.aoto` / `v28-envelopes.aoto` / `v28-monitor.aoto` / `v28-warp.aoto` / `v28-lfo.aoto` / `v28-chorus.aoto` / `v28-song.aoto` | 版 28 (チェーンがラックを持てる) にした最初の `aoto` で、同じスクリプトを実行。版 27 の見本とは、版の番号しか違わない (`tests/racks.rs`) |
| `v28-racks.aoto` | 同じ `aoto` で `racks.sh` を実行。ラックが、いまのトラックとマスターにも、履歴 (置く・中のデバイスを抜く・チェーンの中で動かす・最後のデバイスごと消える。Undo・Redo の両方) にも入っている。ラックを作るコマンドがまだないので、置く段だけは `jq` でファイルに書き足す。版 28 より前には、この見本はない |
| `v29-early.aoto` / `v29-history.aoto` / `v29-mixer.aoto` / `v29-transport.aoto` / `v29-devices.aoto` / `v29-launch.aoto` / `v29-assets.aoto` / `v29-routing.aoto` / `v29-follow.aoto` / `v29-sampler.aoto` / `v29-echoes.aoto` / `v29-dynamics.aoto` / `v29-mapping.aoto` / `v29-clips.aoto` / `v29-master.aoto` / `v29-moves.aoto` / `v29-notes.aoto` / `v29-arm.aoto` / `v29-envelopes.aoto` / `v29-monitor.aoto` / `v29-warp.aoto` / `v29-lfo.aoto` / `v29-chorus.aoto` / `v29-song.aoto` / `v29-racks.aoto` | 版 29 (ラックがマクロを持てる) にした最初の `aoto` で、同じスクリプトを実行。版 28 の見本とは、版の番号しか違わない (`tests/macros.rs`) |
| `v29-macros.aoto` | 同じ `aoto` で `macros.sh` を実行。マクロが、いまのトラックとマスターにも、履歴 (置く・先のデバイスを抜く・ラックの外へ出す・ラックごと消す。Undo・Redo の両方) にも入っている。マクロを作るコマンドがまだないので、置く段だけは `jq` でファイルに書き足す。版 29 より前には、この見本はない |
| `v30-early.aoto` / `v30-history.aoto` / `v30-mixer.aoto` / `v30-transport.aoto` / `v30-devices.aoto` / `v30-launch.aoto` / `v30-assets.aoto` / `v30-routing.aoto` / `v30-follow.aoto` / `v30-sampler.aoto` / `v30-echoes.aoto` / `v30-dynamics.aoto` / `v30-mapping.aoto` / `v30-clips.aoto` / `v30-master.aoto` / `v30-moves.aoto` / `v30-notes.aoto` / `v30-arm.aoto` / `v30-envelopes.aoto` / `v30-monitor.aoto` / `v30-warp.aoto` / `v30-lfo.aoto` / `v30-chorus.aoto` / `v30-song.aoto` / `v30-racks.aoto` / `v30-macros.aoto` | 版 30 (履歴の段が、マクロの位置だけの書き換えを持てる) にした最初の `aoto` で、同じスクリプトを実行。版 29 の見本とは、版の番号しか違わない (`tests/macros.rs`) |
| `v30-turns.aoto` | 同じ `aoto` で `turns.sh` を実行。マクロを回した段 (先と一緒・位置だけ・続けて回してまとまったもの・表を変えた段をはさんだもの) が、Undo と Redo の両方にある。版 30 より前には、この見本はない |
| `v31-early.aoto` / `v31-history.aoto` / `v31-mixer.aoto` / `v31-transport.aoto` / `v31-devices.aoto` / `v31-launch.aoto` / `v31-assets.aoto` / `v31-routing.aoto` / `v31-follow.aoto` / `v31-sampler.aoto` / `v31-echoes.aoto` / `v31-dynamics.aoto` / `v31-mapping.aoto` / `v31-clips.aoto` / `v31-master.aoto` / `v31-moves.aoto` / `v31-notes.aoto` / `v31-arm.aoto` / `v31-envelopes.aoto` / `v31-monitor.aoto` / `v31-warp.aoto` / `v31-lfo.aoto` / `v31-chorus.aoto` / `v31-song.aoto` / `v31-racks.aoto` / `v31-macros.aoto` / `v31-turns.aoto` | 版 31 (履歴の段が、曲の配置の場所だけの書き換えを持てる) にした最初の `aoto` で、同じスクリプトを実行。版 30 の見本とは、版の番号しか違わない。`v31-song.aoto` だけは、動かした段の形も違う (`tests/song_moved.rs`) |
| `v32-early.aoto` / `v32-history.aoto` / `v32-mixer.aoto` / `v32-transport.aoto` / `v32-devices.aoto` / `v32-launch.aoto` / `v32-assets.aoto` / `v32-routing.aoto` / `v32-follow.aoto` / `v32-sampler.aoto` / `v32-echoes.aoto` / `v32-dynamics.aoto` / `v32-mapping.aoto` / `v32-clips.aoto` / `v32-master.aoto` / `v32-moves.aoto` / `v32-notes.aoto` / `v32-arm.aoto` / `v32-envelopes.aoto` / `v32-monitor.aoto` / `v32-warp.aoto` / `v32-lfo.aoto` / `v32-chorus.aoto` / `v32-song.aoto` / `v32-racks.aoto` / `v32-macros.aoto` / `v32-turns.aoto` | 版 32 (MIDI の割り当てが、マクロを指せる) にした最初の `aoto` で、同じスクリプトを実行。版 31 の見本とは、版の番号しか違わない (`tests/macros.rs`) |
| `v32-controls.aoto` | 同じ `aoto` で `controls.sh` を実行。マクロを指す MIDI の割り当て (トラックとマスター) が、いまの表にも、履歴 (足す・範囲・消す・マクロごと、ラックごと消す。Undo・Redo の両方) にもある。版 32 より前には、この見本はない |
| `v33-early.aoto` / `v33-history.aoto` / `v33-mixer.aoto` / `v33-transport.aoto` / `v33-devices.aoto` / `v33-launch.aoto` / `v33-assets.aoto` / `v33-routing.aoto` / `v33-follow.aoto` / `v33-sampler.aoto` / `v33-echoes.aoto` / `v33-dynamics.aoto` / `v33-mapping.aoto` / `v33-clips.aoto` / `v33-master.aoto` / `v33-moves.aoto` / `v33-notes.aoto` / `v33-arm.aoto` / `v33-envelopes.aoto` / `v33-monitor.aoto` / `v33-warp.aoto` / `v33-lfo.aoto` / `v33-chorus.aoto` / `v33-song.aoto` / `v33-racks.aoto` / `v33-macros.aoto` / `v33-turns.aoto` / `v33-controls.aoto` | 版 33 (トラックが、曲の時間に沿った線を持てる) にした最初の `aoto` で、同じスクリプトを実行。版 32 の見本とは、版の番号しか違わない (`tests/song_lines.rs`)。`sampler` だけは、履歴の段も違う: 値を変えない書き換えを、段に残さなくなった (#329。`tests/format.rs` の `LAST_VERSION_KEEPING_IDLE_CHANGES`) |
| `v33-lines.aoto` | 同じ `aoto` で `lines.sh` を実行。曲の時間の線が、いまのトラックとグループにも、履歴 (置く・替える・点を足す・動かす・消す・線を消す、先のデバイス・センド・トラックごと消す。Undo・Redo の両方) にも入っている。版 33 より前には、この見本はない |
| `v34-early.aoto` / `v34-history.aoto` / `v34-mixer.aoto` / `v34-transport.aoto` / `v34-devices.aoto` / `v34-launch.aoto` / `v34-assets.aoto` / `v34-routing.aoto` / `v34-follow.aoto` / `v34-sampler.aoto` / `v34-echoes.aoto` / `v34-dynamics.aoto` / `v34-mapping.aoto` / `v34-clips.aoto` / `v34-master.aoto` / `v34-moves.aoto` / `v34-notes.aoto` / `v34-arm.aoto` / `v34-envelopes.aoto` / `v34-monitor.aoto` / `v34-warp.aoto` / `v34-lfo.aoto` / `v34-chorus.aoto` / `v34-song.aoto` / `v34-racks.aoto` / `v34-macros.aoto` / `v34-turns.aoto` / `v34-controls.aoto` / `v34-lines.aoto` | 版 34 (音源にドラムとパッドが増えた) にした最初の `aoto` で、同じスクリプトを実行。版 33 の見本とは、版の番号しか違わない (`tests/pads.rs`) |
| `v34-pads.aoto` | 同じ `aoto` で `pads.sh` を実行。ドラムのパッドが、いまのトラック (ドラムのものと、別の音源のうしろに隠れたもの) にも、履歴 (足す・消す・全部消す・名前・ノートと強さ・音・つまみ、トラックごと消す。Undo・Redo の両方) にも入っている。版 34 より前には、この見本はない |
| `v35-early.aoto` / `v35-history.aoto` / `v35-mixer.aoto` / `v35-transport.aoto` / `v35-devices.aoto` / `v35-launch.aoto` / `v35-assets.aoto` / `v35-routing.aoto` / `v35-follow.aoto` / `v35-sampler.aoto` / `v35-echoes.aoto` / `v35-dynamics.aoto` / `v35-mapping.aoto` / `v35-clips.aoto` / `v35-master.aoto` / `v35-moves.aoto` / `v35-notes.aoto` / `v35-arm.aoto` / `v35-envelopes.aoto` / `v35-monitor.aoto` / `v35-warp.aoto` / `v35-lfo.aoto` / `v35-chorus.aoto` / `v35-song.aoto` / `v35-racks.aoto` / `v35-macros.aoto` / `v35-turns.aoto` / `v35-controls.aoto` / `v35-lines.aoto` / `v35-pads.aoto` | 版 35 (マスターが、曲の時間に沿った線を持てる) にした最初の `aoto` で、同じスクリプトを実行。版 34 の見本とは、版の番号しか違わない (`tests/master_lines.rs`) |
| `v35-moving.aoto` | 同じ `aoto` で `moving.sh` を実行。曲の時間の線が、いまのマスターの音量とデバイスにも、履歴 (置く・替える・点を足す・動かす・消す・線を消す、先のデバイスごと消す。Undo・Redo の両方) にも入っている。版 35 より前には、この見本はない |
| `v36-early.aoto` / `v36-history.aoto` / `v36-mixer.aoto` / `v36-transport.aoto` / `v36-devices.aoto` / `v36-launch.aoto` / `v36-assets.aoto` / `v36-routing.aoto` / `v36-follow.aoto` / `v36-sampler.aoto` / `v36-echoes.aoto` / `v36-dynamics.aoto` / `v36-mapping.aoto` / `v36-clips.aoto` / `v36-master.aoto` / `v36-moves.aoto` / `v36-notes.aoto` / `v36-arm.aoto` / `v36-envelopes.aoto` / `v36-monitor.aoto` / `v36-warp.aoto` / `v36-lfo.aoto` / `v36-chorus.aoto` / `v36-song.aoto` / `v36-racks.aoto` / `v36-macros.aoto` / `v36-turns.aoto` / `v36-controls.aoto` / `v36-lines.aoto` / `v36-pads.aoto` / `v36-moving.aoto` | 版 36 (シーンの名前を変える段と、動かす段が、履歴に入る) にした最初の `aoto` で、同じスクリプトを実行。版 35 の見本とは、版の番号しか違わない (`tests/scenes.rs`) |
| `v36-scenes.aoto` | 同じ `aoto` で `scenes.sh` を実行。シーンを途中に挿す・名前を変える・動かす・複製する・消す段が、履歴 (Undo・Redo の両方) に入っている。版 36 より前には、この見本はない |
| `v37-early.aoto` / `v37-history.aoto` / `v37-mixer.aoto` / `v37-transport.aoto` / `v37-devices.aoto` / `v37-launch.aoto` / `v37-assets.aoto` / `v37-routing.aoto` / `v37-follow.aoto` / `v37-sampler.aoto` / `v37-echoes.aoto` / `v37-dynamics.aoto` / `v37-mapping.aoto` / `v37-clips.aoto` / `v37-master.aoto` / `v37-moves.aoto` / `v37-notes.aoto` / `v37-arm.aoto` / `v37-envelopes.aoto` / `v37-monitor.aoto` / `v37-warp.aoto` / `v37-lfo.aoto` / `v37-chorus.aoto` / `v37-song.aoto` / `v37-racks.aoto` / `v37-macros.aoto` / `v37-turns.aoto` / `v37-controls.aoto` / `v37-lines.aoto` / `v37-pads.aoto` / `v37-moving.aoto` / `v37-scenes.aoto` | 版 37 (トラックを動かす段が、履歴に入る) にした最初の `aoto` で、同じスクリプトを実行。版 36 の見本とは、版の番号しか違わない (`tests/track_places.rs`) |
| `v37-tracks.aoto` | 同じ `aoto` で `tracks.sh` を実行。トラックを動かす・複製する・消す段が、グループごとのものも、履歴 (Undo・Redo の両方) に入っている。版 37 より前には、この見本はない |

版 2 までのスクリプトには、`tempo-set` のあとに `scene-launch` (early は `1`、history は `3`) の行があった。
版 3 からは、プロジェクトファイルに対する起動は断られる (ファイルは何が鳴っているかを持たない) ので、その行は外してある。
版 2 までの見本を上げると、`playing` と、起動だけを記録していた履歴 1 つが外れて、版 3 の見本と同じプロジェクト・履歴・ID になる。
revision だけは、版 2 までが数えていた起動 1 つぶん大きい (`tests/format.rs` の `LAUNCHES_IN_THE_OLD_SCRIPTS`)。

版 4 までのスクリプトは、音作りを `track-set-gain 1 -3` のようなトラックのコマンドで書いていた。版 5 でそのコマンドはなくなり、
同じ値をデバイスのパラメータとして設定する (`device-set-param 1 5 gain_db -3`: トラック 1 の 5 番めのデバイス = 音量)。
設定する値と順は前と同じなので、履歴の段の数も位置の番号も変わらない。違うのは ID だけ: 版 5 からの aoto は、トラックを足すときに
デバイスの ID も配る (トラックのすぐあとの 5 つ)。版 4 までの見本を上げたときは、すでにある ID を動かさずに、デバイスの ID を
`next_id` から足す (`src/migrations/v4_to_v5.rs`)。`tests/format.rs` は、ID を現れた順に振り直して比べる (`LAST_VERSION_BEFORE_DEVICES`)。
版 4 の見本を上げた音が、版 4 の aoto が鳴らした音と 1 ビットも違わないことは、音源を作り直す (#26) まで `aoto-harness/tests/legacy_audio.rs` が確かめていた
(音を意図して変えたので、そのテストは外した。チェーンの加工が前と同じことは `aoto-engine/src/chain.rs` のテストが確かめ続ける)。
いまは `aoto-harness/tests/migrated_audio.rs` が、どの版の見本を上げても同じビットの音になること、版 5 の見本とは (ノートの ID を
そろえれば) 同じビットの音になることを確かめ、その音のハッシュを OS と CPU ごとに記録している。ID をそろえないと違うのは hat の雑音の列だけ
(種がノートの ID なので、ID の振り方が違うと、同じ統計の別の列になる)。

版 5 の見本は、版 5 を入れたプルリクエスト (#85) の中で 1 度作り直した: 履歴のパラメータの変更が、トラックとデバイスを位置ではなく
ID で指すようになったため (レビューでの指摘)。版 5 の aoto は、そのプルリクエストがマージされるまで、どこにも出ていない。
マージされたあとは、ほかの見本と同じで、書き換えない。

## 版 4 の aoto の答え (`v4-verdicts.tsv`)

`tests/differential.rs` は、版 0 から 4 の見本と、それを 1 か所ずつ壊したファイル (1136 個) を作り、いまの aoto が
開ける・断るの答えが、版 4 を最後に読み書きした aoto (`10aa0b8`) の答えと同じことを確かめる。その答えの記録が `v4-verdicts.tsv`
(`verdicts.sh` が、版 4 の aoto のバイナリに 1 つずつ開かせて書く)。**記録は書き換えない**: テストの場合を足したときは、
`10aa0b8` をビルドして `verdicts.sh` を実行し、足した行だけが増えることを確かめる (手順は `tests/differential.rs` の先頭)。

```sh
AOTO=target/debug/aoto OUT=/tmp/v3-history.aoto sh crates/aoto-file/tests/fixtures/history.sh
```

## 版を上げたとき

新しい版の `aoto` で `make.sh` を実行し、その版の見本を全部足す (ほかの版の見本はそのまま残す)。作業は一時フォルダでするので、できあがったファイルのほかは残らない。

```sh
AOTO=target/debug/aoto sh crates/aoto-file/tests/fixtures/make.sh <N>
```

足し忘れると `every_version_has_a_fixture` が落ちる。手順の書き方は `src/migrations/mod.rs`。
| `v38-early.aoto` / `v38-history.aoto` / `v38-mixer.aoto` / `v38-transport.aoto` / `v38-devices.aoto` / `v38-launch.aoto` / `v38-assets.aoto` / `v38-routing.aoto` / `v38-follow.aoto` / `v38-sampler.aoto` / `v38-echoes.aoto` / `v38-dynamics.aoto` / `v38-mapping.aoto` / `v38-clips.aoto` / `v38-master.aoto` / `v38-moves.aoto` / `v38-notes.aoto` / `v38-arm.aoto` / `v38-envelopes.aoto` / `v38-monitor.aoto` / `v38-warp.aoto` / `v38-lfo.aoto` / `v38-chorus.aoto` / `v38-song.aoto` / `v38-racks.aoto` / `v38-macros.aoto` / `v38-turns.aoto` / `v38-controls.aoto` / `v38-lines.aoto` / `v38-pads.aoto` / `v38-moving.aoto` / `v38-scenes.aoto` / `v38-tracks.aoto` | 版 38 (シーンのフォローアクションが入る) にした最初の `aoto` で、同じスクリプトを実行。版 37 の見本とは、版の番号しか違わない (`tests/scene_follow.rs`) |
| `v38-rows.aoto` | 同じ `aoto` で `rows.sh` を実行。シーンのフォローアクションを付ける・替える・外す段と、付いたシーンを複製する・消す段が、履歴 (Undo・Redo の両方) に入っている。版 38 より前には、この見本はない |
| `v39-early.aoto` / `v39-history.aoto` / `v39-mixer.aoto` / `v39-transport.aoto` / `v39-devices.aoto` / `v39-launch.aoto` / `v39-assets.aoto` / `v39-routing.aoto` / `v39-follow.aoto` / `v39-sampler.aoto` / `v39-echoes.aoto` / `v39-dynamics.aoto` / `v39-mapping.aoto` / `v39-clips.aoto` / `v39-master.aoto` / `v39-moves.aoto` / `v39-notes.aoto` / `v39-arm.aoto` / `v39-envelopes.aoto` / `v39-monitor.aoto` / `v39-warp.aoto` / `v39-lfo.aoto` / `v39-chorus.aoto` / `v39-song.aoto` / `v39-racks.aoto` / `v39-macros.aoto` / `v39-turns.aoto` / `v39-controls.aoto` / `v39-lines.aoto` / `v39-pads.aoto` / `v39-moving.aoto` / `v39-scenes.aoto` / `v39-tracks.aoto` / `v39-rows.aoto` | 版 39 (音源に FM が入る) にした最初の `aoto` で、同じスクリプトを実行。版 38 の見本とは、版の番号と、音源ごとの `fm_*` の既定値しか違わない (`tests/fm.rs`) |
| `v39-fm.aoto` | 同じ `aoto` で `fm.sh` を実行。FM を選ぶ・設定を変える・別の音源に替える・トラックごと消す段が、履歴 (Undo・Redo の両方) に入っている。版 39 より前には、この見本はない |
| `v40-early.aoto` / `v40-history.aoto` / `v40-mixer.aoto` / `v40-transport.aoto` / `v40-devices.aoto` / `v40-launch.aoto` / `v40-assets.aoto` / `v40-routing.aoto` / `v40-follow.aoto` / `v40-sampler.aoto` / `v40-echoes.aoto` / `v40-dynamics.aoto` / `v40-mapping.aoto` / `v40-clips.aoto` / `v40-master.aoto` / `v40-moves.aoto` / `v40-notes.aoto` / `v40-arm.aoto` / `v40-envelopes.aoto` / `v40-monitor.aoto` / `v40-warp.aoto` / `v40-lfo.aoto` / `v40-chorus.aoto` / `v40-song.aoto` / `v40-racks.aoto` / `v40-macros.aoto` / `v40-turns.aoto` / `v40-controls.aoto` / `v40-lines.aoto` / `v40-pads.aoto` / `v40-moving.aoto` / `v40-scenes.aoto` / `v40-tracks.aoto` / `v40-rows.aoto` / `v40-fm.aoto` | 版 40 (パッドが、出るチェーンを名指しできる) にした最初の `aoto` で、同じスクリプトを実行。版 39 の見本とは、版の番号しか違わない (`tests/exits.rs`) |
| `v40-exits.aoto` | 同じ `aoto` で `exits.sh` を実行。いまの状態にも、履歴 (Undo・Redo の両方) にも、パッドの名指し (効いているものと、休んでいるもの) が入っている。版 40 より前には、この見本はない |
| `v41-early.aoto` / `v41-history.aoto` / `v41-mixer.aoto` / `v41-transport.aoto` / `v41-devices.aoto` / `v41-launch.aoto` / `v41-assets.aoto` / `v41-routing.aoto` / `v41-follow.aoto` / `v41-sampler.aoto` / `v41-echoes.aoto` / `v41-dynamics.aoto` / `v41-mapping.aoto` / `v41-clips.aoto` / `v41-master.aoto` / `v41-moves.aoto` / `v41-notes.aoto` / `v41-arm.aoto` / `v41-envelopes.aoto` / `v41-monitor.aoto` / `v41-warp.aoto` / `v41-lfo.aoto` / `v41-chorus.aoto` / `v41-song.aoto` / `v41-racks.aoto` / `v41-macros.aoto` / `v41-turns.aoto` / `v41-controls.aoto` / `v41-lines.aoto` / `v41-pads.aoto` / `v41-moving.aoto` / `v41-scenes.aoto` / `v41-tracks.aoto` / `v41-rows.aoto` / `v41-fm.aoto` / `v41-exits.aoto` | 版 41 (線と LFO が FM の値を動かせる) にした最初の `aoto` で、同じスクリプトを実行。版 40 の見本とは、版の番号しか違わない (`tests/fm_moves.rs`) |
| `v41-fm-moves.aoto` | 同じ `aoto` で `fm-moves.sh` を実行。FM の比・ずれ・深さを動かすクリップのエンベロープ・曲の線・LFO を、足す・直す・消す段が、履歴 (Undo・Redo の両方) に入っている。版 41 より前には、この見本はない |
