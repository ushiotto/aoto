/**
 * 画像が基準と同じだと言う決まり。同じコンテナなら描いた結果はほとんど 1 画素まで同じになるので、許すのは色のごく小さな揺れ
 * (threshold) だけ。パレットの色を少し変えただけでも違うものになる。比べるときと、基準を置き換えるとき (adoptPictures.ts) の両方が使う。
 */
export const SAME_PICTURE = { threshold: 0.01, maxDiffPixels: 0 };
