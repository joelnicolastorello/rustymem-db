//! A small stemmer for Spanish and English: it folds accents and cuts common endings, so that
//! `despliegue`, `despliega`, `desplegar` and `desplegado` share one stem (decision 0030).

/// Endings that may be cut, longest first; one is cut per pass and the stem keeps three letters.
const SUFFIXES: &[&str] = &[
    "amientos", "imientos", "aciones", "iciones", "amiento", "imiento", "ariamos", "eriamos",
    "iriamos", "aremos", "eremos", "iremos", "abamos", "ations", "amente", "ieron", "iendo",
    "yendo", "iamos", "acion", "icion", "ation", "ments", "mente", "ados", "adas", "idos", "idas",
    "aron", "ando", "aban", "abas", "amos", "emos", "imos", "ment", "ings", "ado", "ada", "ido",
    "ida", "aba", "ing", "ers", "ar", "er", "ir", "an", "as", "es", "os", "ed", "en", "a", "e",
    "o", "s",
];

/// Shortest stem a cut may leave, in letters.
const MIN_STEM: usize = 3;

/// Shortest stem a diphthong may be reduced to (`ie` → `e`, `ue` → `o`), in letters.
const MIN_REDUCED: usize = 5;

/// The stems of every word of a text, separated by spaces.
pub(crate) fn stem_text(text: &str) -> String {
    words(text).map(stem_word).collect::<Vec<_>>().join(" ")
}

/// The words of a text: runs of letters and digits.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// The stem of one word; a word that is not plain Latin letters, or is shorter than four, is
/// only folded.
pub(crate) fn stem_word(word: &str) -> String {
    let folded = fold(word);
    if folded.len() < 4 || !folded.chars().all(|c| c.is_ascii_lowercase()) {
        return folded;
    }
    let (mut stem, mut cut) = strip(&folded);
    // A plural leaves a word that may still carry an ending: `tokens`, `ordenes`.
    if matches!(cut, "s" | "es") {
        let (again, second) = strip(stem);
        if !second.is_empty() {
            (stem, cut) = (again, second);
        }
    }
    let mut stem = spelling(stem, cut);
    if stem.len() > 3 && stem.ends_with('y') {
        stem.pop();
        stem.push('i');
    }
    reduce_diphthong(stem)
}

/// Lowercases and drops the accents of Spanish and other Western letters.
pub(crate) fn fold(word: &str) -> String {
    word.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect()
}

// Cuts the longest ending that leaves a long enough stem; `ss` keeps its last `s`.
fn strip(word: &str) -> (&str, &'static str) {
    SUFFIXES
        .iter()
        .find(|suffix| {
            word.len() >= suffix.len() + MIN_STEM
                && word.ends_with(*suffix)
                && !(**suffix == "s" && word.ends_with("ss"))
        })
        .map_or((word, ""), |suffix| {
            (&word[..word.len() - suffix.len()], *suffix)
        })
}

// Undoes spelling that only follows the cut ending: `gu`/`qu` before e or i, and the doubled
// consonant of English `-ing`/`-ed`.
fn spelling(stem: &str, cut: &str) -> String {
    let mut stem = stem.to_owned();
    let front_vowel = cut.starts_with('e') || cut.starts_with('i');
    if front_vowel && stem.len() > MIN_STEM && stem.ends_with("gu") {
        stem.pop();
    } else if front_vowel && stem.len() > MIN_STEM && stem.ends_with("qu") {
        stem.truncate(stem.len() - 2);
        stem.push('c');
    }
    let english = matches!(cut, "ing" | "ings" | "ed");
    let bytes = stem.as_bytes();
    if english && bytes.len() > MIN_STEM {
        let (last, before) = (bytes[bytes.len() - 1], bytes[bytes.len() - 2]);
        if last == before && !b"aeioulsfz".contains(&last) {
            stem.pop();
        }
    }
    stem
}

// Reduces the last `ie` to `e` and `ue` (not after g or q) to `o`, when the stem stays long:
// `desplieg` → `despleg`, `muestr` → `mostr`, but `vient` keeps apart from `vent`.
fn reduce_diphthong(stem: String) -> String {
    let bytes = stem.as_bytes();
    let found = (1..bytes.len())
        .rev()
        .find_map(|at| match (bytes[at - 1], bytes[at]) {
            (b'i', b'e') => Some((at - 1, "e")),
            (b'u', b'e') if at < 2 || !matches!(bytes[at - 2], b'g' | b'q') => Some((at - 1, "o")),
            _ => None,
        });
    match found {
        Some((at, single)) if stem.len() > MIN_REDUCED => {
            format!("{}{single}{}", &stem[..at], &stem[at + 2..])
        }
        _ => stem,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every word of a family must share the first word's stem.
    fn same_stem(words: &[&str]) {
        let first = stem_word(words[0]);
        for word in words {
            assert_eq!(stem_word(word), first, "{word}");
        }
    }

    #[test]
    fn spanish_verb_and_noun_forms_share_a_stem() {
        same_stem(&[
            "despliegue",
            "despliega",
            "desplegar",
            "desplegado",
            "despliegues",
            "despliegan",
            "desplegando",
            "desplegamos",
            "DESPLIEGUE",
        ]);
        assert_eq!(stem_word("despliegue"), "despleg");
        same_stem(&["instalación", "instalar", "instalado", "instalaciones"]);
        same_stem(&["muestra", "mostrar", "mostrado"]);
        same_stem(&["busque", "buscar", "buscando"]);
        same_stem(&["servicio", "servicios"]);
        same_stem(&["orden", "órdenes"]);
        same_stem(&["lenta", "lentamente"]);
    }

    #[test]
    fn english_forms_share_a_stem() {
        same_stem(&["deploy", "deploys", "deployed", "deploying", "deployment"]);
        same_stem(&["configure", "configured", "configuring", "configuration"]);
        same_stem(&["server", "servers"]);
        same_stem(&["token", "tokens"]);
        same_stem(&["stop", "stopped", "stopping"]);
        same_stem(&["entry", "entries"]);
        same_stem(&["process", "processes"]);
        same_stem(&["user", "users"]);
    }

    #[test]
    fn unrelated_words_stay_apart() {
        for (one, other) in [
            ("venta", "viento"),
            ("venta", "ventana"),
            ("fuego", "fog"),
            ("puerto", "port"),
            ("despliegue", "desplegable"),
            ("class", "clase"),
        ] {
            assert_ne!(stem_word(one), stem_word(other), "{one} {other}");
        }
    }

    #[test]
    fn short_and_non_latin_words_are_only_folded() {
        assert_eq!(stem_word("Año"), "ano");
        assert_eq!(stem_word("ssh"), "ssh");
        assert_eq!(stem_word("v2024"), "v2024");
        assert_eq!(stem_word("сервер"), "сервер");
        assert_eq!(
            stem_text("Despliegue: 3 servidores, ok"),
            "despleg 3 servidor ok"
        );
    }
}
