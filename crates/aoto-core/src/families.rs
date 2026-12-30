//! 1 つの enum を、組ごとの借用の enum に分ける (`commands!` と `changes!` が使う)。
//!
//! もとの enum は、組のない 1 つの enum のまま (JSON も型も、組を知らない)。分けるのは、すべての variant を受ける `match` を、
//! 組ごとのファイルに置くため: variant を足すと、腕の足りないファイルをコンパイラが言う。

/// 組の enum の型。`history` の組は中身を持たないので、借りるものがない。
macro_rules! family_type {
    (history $group:ident $life:lifetime) => { family::$group };
    ($class:ident $group:ident $life:lifetime) => { family::$group<$life> };
}

/// 組 1 つの enum。
macro_rules! family_enum {
    ($vis:vis history $group:ident { $($variant:ident {})* }) => {
        #[derive(Debug, Clone, Copy)]
        $vis enum $group {
            $($variant {},)*
        }
    };
    ($vis:vis $class:ident $group:ident { $($variant:ident { $($field:ident: $type:ty,)* })* }) => {
        #[derive(Debug, Clone, Copy)]
        $vis enum $group<'a> {
            $($variant { $($field: &'a $type),* },)*
        }
    };
}

/// `$owner` の、組の enum (`family::*`)、それをまとめた `Family`、`$owner::family()`。先頭の属性は、`family` に付く。
macro_rules! families {
    ($(#[$attribute:meta])* $vis:vis $owner:ident {
        $($class:ident $group:ident { $($variant:ident { $($field:ident: $type:ty,)* })* })*
    }) => {
        #[doc = concat!("[`", stringify!($owner), "`] を組に分けて借りたもの ([`", stringify!($owner), "::family`])。組ごとのファイルで、抜けのない `match` を書くためにある。")]
        #[doc = concat!("作るのは `", stringify!($owner), "` のほうで、これを組み立てる口は要らない。")]
        #[derive(Debug, Clone, Copy)]
        $vis enum Family<'a> {
            $($group($crate::families::family_type!($class $group 'a)),)*
        }

        /// 組ごとの、借用の enum。
        $(#[$attribute])*
        $vis mod family {
            use super::*;

            $($crate::families::family_enum! {
                $vis $class $group { $($variant { $($field: $type,)* })* }
            })*
        }

        impl $owner {
            /// どの組か。
            #[must_use]
            $vis const fn family(&self) -> Family<'_> {
                match self {
                    $($(
                        Self::$variant { $($field),* } => {
                            Family::$group(family::$group::$variant { $($field),* })
                        }
                    )*)*
                }
            }
        }
    };
}

pub(crate) use {families, family_enum, family_type};
