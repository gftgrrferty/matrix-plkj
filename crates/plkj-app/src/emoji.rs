//! リアクション用の絵文字一覧とショートコード（メッセージ内容として使う。アイコンの代用ではない）。

pub const EMOJIS: &[(&str, &str)] = &[
    ("thumbsup", "👍"), ("thumbsdown", "👎"), ("heart", "❤️"), ("joy", "😂"), ("smile", "😄"), ("grin", "😁"),
    ("laughing", "😆"), ("wink", "😉"), ("blush", "😊"), ("heart_eyes", "😍"), ("kissing_heart", "😘"), ("thinking", "🤔"),
    ("neutral", "😐"), ("expressionless", "😑"), ("rolling_eyes", "🙄"), ("smirk", "😏"), ("sweat_smile", "😅"), ("cry", "😢"),
    ("sob", "😭"), ("angry", "😠"), ("rage", "😡"), ("scream", "😱"), ("flushed", "😳"), ("sleeping", "😴"),
    ("sunglasses", "😎"), ("partying", "🥳"), ("pleading", "🥺"), ("upside_down", "🙃"), ("relieved", "😌"), ("yum", "😋"),
    ("innocent", "😇"), ("nerd", "🤓"), ("hugging", "🤗"), ("shushing", "🤫"), ("zipper_mouth", "🤐"), ("mask", "😷"),
    ("skull", "💀"), ("ghost", "👻"), ("alien", "👽"), ("robot", "🤖"), ("poop", "💩"), ("clown", "🤡"),
    ("clap", "👏"), ("pray", "🙏"), ("raised_hands", "🙌"), ("ok_hand", "👌"), ("wave", "👋"), ("muscle", "💪"),
    ("v", "✌️"), ("metal", "🤘"), ("point_up", "☝️"), ("eyes", "👀"), ("handshake", "🤝"), ("fist", "✊"),
    ("tada", "🎉"), ("sparkles", "✨"), ("fire", "🔥"), ("100", "💯"), ("star", "⭐"), ("rocket", "🚀"),
    ("check", "✅"), ("x", "❌"), ("warning", "⚠️"), ("question", "❓"), ("exclamation", "❗"), ("zap", "⚡"),
    ("broken_heart", "💔"), ("two_hearts", "💕"), ("yellow_heart", "💛"), ("green_heart", "💚"), ("blue_heart", "💙"), ("purple_heart", "💜"),
    ("coffee", "☕"), ("beer", "🍺"), ("pizza", "🍕"), ("cake", "🍰"), ("sushi", "🍣"), ("ramen", "🍜"),
    ("cat", "🐱"), ("dog", "🐶"), ("panda", "🐼"), ("penguin", "🐧"), ("frog", "🐸"), ("crab", "🦀"),
    ("sun", "☀️"), ("moon", "🌙"), ("rainbow", "🌈"), ("snowflake", "❄️"), ("cherry_blossom", "🌸"), ("tree", "🌳"),
    ("gift", "🎁"), ("bulb", "💡"), ("memo", "📝"), ("bell", "🔔"), ("lock", "🔒"), ("key", "🔑"),
    ("hourglass", "⌛"), ("trophy", "🏆"), ("medal", "🏅"), ("music", "🎵"), ("video_game", "🎮"), ("computer", "💻"),
];

/// ショートコードの前方一致→部分一致で探す
pub fn search(q: &str) -> Vec<(&'static str, &'static str)> {
    let q = q.trim_matches(':').to_lowercase();
    let mut out: Vec<(&str, &str)> = EMOJIS.iter().copied().filter(|(c, _)| c.starts_with(&q)).collect();
    out.extend(EMOJIS.iter().copied().filter(|(c, _)| !c.starts_with(&q) && c.contains(&q)));
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_prefix_first() {
        let r = super::search("hea");
        assert_eq!(r[0].0, "heart");
        assert!(r.iter().any(|(c, _)| *c == "heart_eyes"));
        assert!(super::search("zzzz").is_empty());
    }
}

/// SAS 認証の絵文字の名前（Matrix 仕様の 64 種）を日本語にする
pub fn sas_name_ja(en: &str) -> &str {
    match en {
        "Dog" => "犬", "Cat" => "猫", "Lion" => "ライオン", "Horse" => "馬", "Unicorn" => "ユニコーン", "Pig" => "ブタ",
        "Elephant" => "ゾウ", "Rabbit" => "うさぎ", "Panda" => "パンダ", "Rooster" => "ニワトリ", "Penguin" => "ペンギン",
        "Turtle" => "亀", "Fish" => "魚", "Octopus" => "たこ", "Butterfly" => "ちょうちょ", "Flower" => "花", "Tree" => "木",
        "Cactus" => "サボテン", "Mushroom" => "きのこ", "Globe" => "地球", "Moon" => "月", "Cloud" => "雲", "Fire" => "炎",
        "Banana" => "バナナ", "Apple" => "リンゴ", "Strawberry" => "いちご", "Corn" => "とうもろこし", "Pizza" => "ピザ",
        "Cake" => "ケーキ", "Heart" => "ハート", "Smiley" => "笑顔", "Robot" => "ロボット", "Hat" => "帽子", "Glasses" => "めがね",
        "Spanner" => "スパナ", "Santa" => "サンタ", "Thumbs Up" => "いいね", "Umbrella" => "傘", "Hourglass" => "砂時計",
        "Clock" => "時計", "Gift" => "ギフト", "Light Bulb" => "電球", "Book" => "本", "Pencil" => "鉛筆", "Paperclip" => "クリップ",
        "Scissors" => "はさみ", "Lock" => "錠前", "Key" => "鍵", "Hammer" => "金づち", "Telephone" => "電話機", "Flag" => "旗",
        "Train" => "電車", "Bicycle" => "自転車", "Aeroplane" => "飛行機", "Rocket" => "ロケット", "Trophy" => "トロフィー",
        "Ball" => "ボール", "Guitar" => "ギター", "Trumpet" => "トランペット", "Bell" => "ベル", "Anchor" => "いかり",
        "Headphones" => "ヘッドホン", "Folder" => "フォルダー", "Pin" => "画びょう",
        other => other,
    }
}
