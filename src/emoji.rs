//! Offline emoji search and a DPI-aware atlas from the installed Windows emoji font.
use crate::draw::{rgb, sc, Canvas, R};
use std::{
    cell::RefCell,
    ffi::c_void,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    w,
    Win32::{Foundation::RECT, Graphics::Gdi::*},
};

#[derive(Debug, Clone, Copy)]
pub struct Emoji {
    pub glyph: &'static str,
    pub keywords: &'static str,
    pub category: usize,
}

pub const CATEGORIES: &[&str] = &["Смайлы", "Жесты", "Любовь", "Жизнь", "Природа", "Знаки"];

macro_rules! catalogue {
    ($($category:literal => { $($glyph:literal $keywords:literal,)+ })+) => {
        &[$($(Emoji { glyph: $glyph, keywords: $keywords, category: $category },)+)+]
    }
}

pub const EMOJI: &[Emoji] = catalogue! {
    0 => {
        "😀" "улыбка радость смайлик smile happy grin",
        "😃" "весело улыбка радость smile joy happy",
        "😄" "счастье радость улыбка smile laugh happy",
        "😁" "зубы улыбка довольный grin smile teeth",
        "😆" "смех смешно хаха laugh haha",
        "😅" "улыбка пот неловко sweat smile",
        "😂" "смех слезы ржу смешно laugh tears joy lol",
        "🤣" "хохот смех смешно ржу катаюсь rofl lol laugh",
        "🙂" "улыбка улыбнулся слегка smile",
        "🙃" "ирония перевернутый улыбка sarcasm upside down",
        "😉" "подмигивание подмигнуть шутка wink",
        "😊" "улыбка смущение милый спасибо blush smile",
        "😇" "ангел нимб невинный angel halo",
        "🥰" "любовь сердечки обожаю влюблен love hearts",
        "😍" "любовь влюблен глаза сердце heart eyes love",
        "🤩" "восторг звезды глаза восхищение stars wow",
        "😘" "поцелуй целую сердце kiss heart",
        "😋" "вкусно язык обед yummy delicious",
        "😜" "подмигивание язык дразню wink tongue",
        "🤪" "безумие дурачусь язык crazy fun",
        "😎" "очки круто класс cool sunglasses",
        "🥳" "праздник поздравляю день рождения party birthday",
        "🤗" "обнимаю объятия hug hugs",
        "🤭" "ой хихи смех рот oops giggle",
        "🤫" "тихо секрет тишина hush quiet secret",
        "🤔" "думаю задумался вопрос хм thinking hmm",
        "🫡" "честь принято салют есть salute yes",
        "🤨" "сомнение бровь серьезно raised eyebrow doubt",
        "😐" "нейтрально без эмоций neutral",
        "😶" "молчу нет слов silent speechless",
        "😏" "усмешка хитрый ухмылка smirk",
        "😒" "недоволен скучно unamused annoyed",
        "🙄" "глаза закатываю раздражение eyes roll",
        "😬" "неловко зубы гримаса grimace awkward",
        "😌" "облегчение спокойно выдох relief relaxed",
        "😔" "грусть задумчивость жаль sad pensive",
        "😴" "сплю сон устал отдых sleep tired",
        "🤤" "слюни хочу вкусно drool",
        "😷" "маска болезнь вирус mask sick",
        "🤒" "температура заболел градусник sick fever",
        "🤢" "тошнота плохо фу sick nausea",
        "🥵" "жарко жара пот hot",
        "🥶" "холодно мороз мерзну cold freezing",
        "🤯" "взрыв мозг шок mind blown",
        "😕" "смущение растерянность непонятно confused",
        "🫠" "таю растаял melting",
        "😮" "удивление ого вау surprise wow",
        "😳" "стыд смущение покраснел flushed blush",
        "🥺" "пожалуйста прошу жалко pleading please",
        "🥹" "слезы растроган спасибо tears moved",
        "🥲" "слеза улыбка радость smile tear",
        "😢" "плачу слеза грусть cry sad",
        "😭" "рыдаю плачу слезы грусть crying sob",
        "😱" "ужас страх крик шок scream fear",
        "😰" "нервы тревога страх пот anxious sweat",
        "😩" "устал измучен tired weary",
        "😤" "злюсь пар фыркаю angry steam",
        "😡" "злость гнев злой ярость angry mad",
        "🤬" "ругаюсь гнев мат злость curse rage",
        "😈" "дьявол чертик хитрость devil",
        "💀" "череп смерть умер skull dead",
        "🤡" "клоун шутка clown",
        "👻" "призрак привидение ghost",
        "🤖" "робот бот ии robot ai",
        "💩" "какашка плохо фу poop",
    }
    1 => {
        "👍" "палец вверх хорошо отлично класс лайк да согласен thumbs up like yes",
        "👎" "палец вниз плохо нет дизлайк thumbs down dislike no",
        "👌" "ок окей отлично хорошо ok okay perfect",
        "👋" "привет пока машу рука wave hello bye",
        "👏" "аплодисменты браво хлопаю clap applause",
        "🙌" "ура руки вверх праздник hooray hands",
        "🤝" "согласен рукопожатие договорились handshake deal",
        "🙏" "пожалуйста спасибо молитва прошу pray thanks please",
        "🫶" "руки сердце люблю любовь heart hands love",
        "💪" "бицепс сила спорт muscle strong",
        "✌️" "мир победа два victory peace",
        "🤞" "удача пальцы крест luck fingers crossed",
        "🤟" "люблю тебя жест love you",
        "🤘" "рок коза металл horns rock",
        "🤙" "позвони звонок связь call me",
        "🫰" "сердце пальцы любовь finger heart",
        "✋" "стоп ладонь пять рука hand stop",
        "🤚" "ладонь рука поднятая hand",
        "👊" "кулак удар fist punch",
        "✊" "кулак сила солидарность fist power",
        "🤛" "кулак влево fist left",
        "🤜" "кулак вправо fist right",
        "🤲" "ладони руки palms hands",
        "👉" "палец вправо сюда right point",
        "👈" "палец влево туда left point",
        "👇" "палец вниз ниже down point",
        "👆" "палец вверх выше up point",
        "☝️" "палец внимание вверх один index up one",
        "🫵" "ты вы палец you point",
        "🤏" "немного чуть мало pinch small",
        "✍️" "пишу подпись рука write sign",
        "👀" "глаза смотрю вижу eyes look",
        "👁️" "глаз зрение eye",
        "🧠" "мозг ум идея brain smart",
        "🤷" "не знаю пожимаю плечами shrug idk",
        "🤦" "рука лицо фейспалм facepalm",
        "🙋" "вопрос я поднимаю руку raise hand",
        "🙅" "запрет нет жест no stop",
        "🙆" "согласие ок руки yes ok",
        "💃" "танцы танцую веселье dance",
    }
    2 => {
        "❤️" "красное сердце любовь люблю red heart love",
        "🧡" "оранжевое сердце любовь orange heart love",
        "💛" "желтое сердце любовь yellow heart love",
        "💚" "зеленое сердце любовь green heart love",
        "💙" "синее голубое сердце любовь blue heart love",
        "💜" "фиолетовое сердце любовь purple heart love",
        "🖤" "черное сердце любовь black heart love",
        "🤍" "белое сердце любовь white heart love",
        "🤎" "коричневое сердце любовь brown heart love",
        "💔" "разбитое сердце боль расставание broken heart",
        "❣️" "сердце знак восклицание heart exclamation",
        "💕" "два сердца вместе любовь two hearts love",
        "💞" "сердца вращаются любовь revolving hearts",
        "💓" "сердце пульс стук beating heart",
        "💗" "сердце растет розовое growing pink heart",
        "💖" "сердце блестит искры sparkling heart",
        "💘" "сердце стрела купидон любовь cupid heart",
        "💝" "сердце подарок лента gift heart ribbon",
        "💋" "губы поцелуй целую kiss lips",
        "💌" "письмо любовь валентинка love letter",
        "💍" "кольцо свадьба помолвка wedding ring",
        "💎" "алмаз бриллиант diamond gem",
        "🌹" "роза любовь цветок rose flower",
        "💐" "букет цветы поздравляю bouquet flowers",
        "🌷" "тюльпан цветок tulip flower",
        "🌸" "сакура цветок весна cherry blossom",
        "🫂" "объятия обнимаю поддержка hug people",
        "💑" "пара вместе любовь couple love",
        "💏" "пара поцелуй kiss couple",
        "👶" "ребенок малыш baby",
        "🧸" "мишка игрушка teddy bear",
        "🎁" "подарок праздник gift present",
    }
    3 => {
        "☕" "кофе чай чашка утро coffee tea",
        "🍵" "зеленый чай чашка tea",
        "🍷" "вино бокал wine",
        "🍺" "пиво кружка beer",
        "🍻" "пиво чокнуться ура beers cheers",
        "🥂" "бокалы тост шампанское champagne cheers",
        "🍕" "пицца еда pizza food",
        "🍔" "бургер еда burger food",
        "🍣" "суши еда sushi food",
        "🍎" "яблоко фрукт apple",
        "🍉" "арбуз лето watermelon",
        "🍓" "клубника ягода strawberry",
        "🍦" "мороженое ice cream",
        "🎂" "торт день рождения поздравляю birthday cake",
        "🎉" "праздник поздравляю ура вечеринка party celebrate",
        "🎊" "конфетти праздник confetti",
        "🎈" "шарик праздник balloon",
        "🎄" "елка новый год рождество christmas tree",
        "🎵" "нота музыка music note",
        "🎧" "наушники музыка headphones",
        "🎮" "игры джойстик game controller",
        "⚽" "футбол мяч спорт football soccer",
        "🏆" "кубок победа чемпион trophy winner",
        "🥇" "медаль золото первое место gold medal",
        "🎯" "цель мишень точно target bullseye",
        "🚀" "ракета запуск вперед rocket launch",
        "✈️" "самолет полет путешествие plane flight",
        "🚗" "автомобиль машина дорога car",
        "🚕" "такси taxi",
        "🚆" "поезд дорога train",
        "🏠" "дом здание home house",
        "🏢" "офис работа office work",
        "💼" "портфель бизнес работа work business",
        "💰" "мешок деньги цена money bag",
        "💸" "деньги расходы money cash",
        "💳" "оплата карта credit card",
        "📱" "телефон мобильный смартфон phone mobile",
        "☎️" "телефон звонок связь call phone",
        "💻" "компьютер ноутбук работа laptop computer",
        "🖥️" "монитор компьютер экран desktop pc",
        "📷" "фото камера camera photo",
        "📅" "дата календарь встреча calendar date",
        "⏰" "будильник время часы alarm clock time",
        "💡" "лампочка идея свет idea light bulb",
        "📝" "запись заметка документ memo note",
        "📋" "буфер обмена список clipboard list",
        "📁" "папка файлы folder files",
        "📎" "скрепка вложение paperclip attachment",
        "📌" "кнопка закрепить важно pin",
        "📍" "место адрес метка location pin",
        "📬" "почта письмо mail post",
        "📦" "коробка посылка доставка box package",
        "🔑" "ключ доступ key",
        "🔒" "закрыто замок защита lock",
        "⚙️" "настройки шестерня settings gear",
        "🔧" "ключ ремонт инструмент wrench tool",
    }
    4 => {
        "🐶" "собака пес щенок dog puppy",
        "🐱" "кот кошка котик cat kitten",
        "😺" "кот кошка радость cat smile",
        "😻" "кот любовь сердце cat love",
        "🐭" "мышь мышка mouse",
        "🐹" "хомяк hamster",
        "🐰" "кролик заяц rabbit bunny",
        "🦊" "лиса лис fox",
        "🐻" "медведь мишка bear",
        "🐼" "панда panda",
        "🐯" "тигр tiger",
        "🦁" "лев lion",
        "🐷" "свинья хрюшка pig",
        "🐸" "лягушка frog",
        "🙈" "обезьяна не вижу стыдно monkey blind",
        "🙉" "обезьяна не слышу monkey ears",
        "🙊" "обезьяна молчу monkey quiet",
        "🐥" "цыпленок chick",
        "🐧" "пингвин penguin",
        "🦉" "сова owl",
        "🦄" "единорог unicorn",
        "🐝" "пчела мед bee honey",
        "🦋" "бабочка butterfly",
        "🦀" "краб раст rust crab",
        "🐳" "кит море whale",
        "🐾" "лапы следы paws",
        "🌱" "росток рост весна seedling",
        "🌻" "подсолнух цветок sunflower",
        "🍀" "клевер удача luck clover",
        "🌿" "зелень лист трава herb",
        "🍁" "осень клен лист autumn leaf",
        "🌳" "дерево лес tree",
        "🌍" "земля мир глобус earth world",
        "☀️" "солнце погода день sun sunny",
        "🌙" "луна ночь moon night",
        "🌈" "радуга цвет rainbow",
        "☁️" "облако погода cloud",
        "🌧️" "дождь погода rain",
        "❄️" "снежинка зима снег snowflake snow",
        "⚡" "молния энергия lightning bolt",
        "🔥" "огонь пожар жарко круто fire hot",
        "💧" "вода капля water drop",
        "🌊" "море волна вода ocean wave",
        "🌅" "рассвет утро солнце sunrise",
    }
    5 => {
        "✅" "галочка готово да ок выполнено check done yes",
        "☑️" "галочка выбор флажок checkbox",
        "✔️" "галочка верно да готово check mark",
        "❌" "крестик нет ошибка отмена cross error no",
        "❎" "крестик квадрат отмена cross cancel",
        "⚠️" "внимание предупреждение важно warning alert",
        "🚫" "запрещено нельзя запрет forbidden prohibited",
        "⛔" "стоп въезд запрещен stop entry",
        "🛑" "стоп знак stop",
        "🚨" "сирена тревога срочно emergency alarm",
        "❗" "восклицательный знак важно внимание exclamation",
        "❓" "вопрос знак непонятно question",
        "‼️" "восклицание важно срочно double exclamation",
        "⁉️" "что вопрос восклицание question exclamation",
        "💯" "сто процентов отлично точно hundred 100",
        "💥" "взрыв бум boom explosion",
        "✨" "искры блеск магия sparkles magic",
        "⭐" "звезда избранное оценка star favorite",
        "🌟" "звезда сияние glowing star",
        "💬" "сообщение чат речь speech chat",
        "💭" "мысль думаю облако thought",
        "🔔" "звонок уведомление колокол bell",
        "🔕" "тихо без звука mute bell",
        "🔗" "ссылка цепь link",
        "🔍" "поиск лупа search find",
        "🆗" "ок хорошо окей ok okay",
        "🆕" "новое новинка new",
        "➕" "плюс добавить plus add",
        "➖" "минус убрать minus remove",
        "➡️" "стрелка вправо далее right arrow",
        "⬅️" "стрелка влево назад left arrow",
        "⬆️" "стрелка вверх выше up arrow",
        "⬇️" "стрелка вниз ниже down arrow",
        "🔄" "обновить повтор стрелки refresh repeat",
        "▶️" "пуск начать играть play start",
        "⏸️" "пауза остановить pause",
        "🔴" "красный круг red circle",
        "🟠" "оранжевый круг orange circle",
        "🟡" "желтый круг yellow circle",
        "🟢" "зеленый круг green circle",
        "🔵" "синий круг blue circle",
        "🟣" "фиолетовый круг purple circle",
        "⚫" "черный круг black circle",
        "⚪" "белый круг white circle",
    }
};

/// Search crosses categories so the user needn't guess a symbol's group beforehand.
pub fn filtered(q: &str, category: usize) -> Vec<&'static Emoji> {
    let normalized = q.to_lowercase().replace('ё', "е").replace('\u{fe0f}', "");
    let terms: Vec<_> = normalized.split_whitespace().collect();
    EMOJI
        .iter()
        .filter(|e| {
            if terms.is_empty() {
                category >= CATEGORIES.len() || category == e.category
            } else {
                terms
                    .iter()
                    .all(|s| e.keywords.contains(*s) || e.glyph.contains(*s))
            }
        })
        .collect()
}

const COLUMNS: i32 = 16;
thread_local! {
    // Negative-cache unavailable Direct2D too. A paint normally draws dozens of cells.
    static CACHE: RefCell<(i32, Option<Atlas>)> = const { RefCell::new((0, None)) };
}

pub fn render(canvas: &mut Canvas, r: R, glyph: &str, size: i32) {
    if r.2 <= 0 || r.3 <= 0 || glyph.is_empty() {
        return;
    }
    let pixels = sc(size, canvas.dpi).clamp(8, 96);
    let mut rect = canvas.rect(r);
    if let Some(index) = EMOJI.iter().position(|e| e.glyph == glyph) {
        let rendered = CACHE.with(|c| {
            let Ok(mut cache) = c.try_borrow_mut() else {
                return false;
            };
            if cache.0 != pixels {
                *cache = (pixels, Atlas::create(pixels));
            }
            cache
                .1
                .as_ref()
                .is_some_and(|a| a.blit(canvas.dc, rect, index as i32))
        });
        if rendered {
            return;
        }
    }
    // GDI fallback for limited desktop sessions and uncommon glyphs outside the atlas.
    let ink = if canvas.dark { 0x97c4ff } else { 0x4956b8 };
    let s = crate::wide(glyph);
    unsafe {
        let font = CreateFontW(
            -pixels,
            0,
            0,
            0,
            FW_NORMAL as _,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            OUT_DEFAULT_PRECIS as _,
            CLIP_DEFAULT_PRECIS as _,
            ANTIALIASED_QUALITY as _,
            DEFAULT_PITCH as _,
            w!("Segoe UI Emoji"),
        );
        if font.is_null() {
            return;
        }
        let prev = SelectObject(canvas.dc, font);
        let old = SetTextColor(canvas.dc, rgb(ink));
        DrawTextW(
            canvas.dc,
            s.as_ptr(),
            (s.len() - 1) as i32,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SetTextColor(canvas.dc, old);
        SelectObject(canvas.dc, prev);
        DeleteObject(font);
    }
}

struct Atlas {
    dc: HDC,
    bitmap: HBITMAP,
    prev: HGDIOBJ,
    side: i32,
}

impl Drop for Atlas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.prev);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

impl Atlas {
    fn create(pixels: i32) -> Option<Self> {
        // All dimensions are bounded by the fixed catalogue and the 96px size cap.
        let side = (pixels * 3 + 1) / 2;
        let width = COLUMNS * side;
        let height = ((EMOJI.len() as i32 + COLUMNS - 1) / COLUMNS) * side;
        let n = (width * height) as usize;
        unsafe {
            // Some DC drivers discard the alpha channel when ending a Direct2D draw.
            // Render once each on black/white, then recover premultiplied BGRA.
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -2 * height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let prev = SelectObject(dc, bitmap);
            if prev.is_null() || prev as isize == -1 {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            let atlas = Self {
                dc,
                bitmap,
                prev,
                side,
            };
            if bits.is_null() {
                return None;
            }
            std::ptr::write_bytes(bits.cast::<u32>(), 0, n * 2);
            rasterize(dc, pixels, side, width, height)?;
            if GdiFlush() == 0 {
                return None;
            }
            // The DIB is still selected into our private DC. No GDI operations run
            // until this slice goes out of scope, and all prior ones are flushed.
            let all = std::slice::from_raw_parts_mut(bits.cast::<u32>(), n * 2);
            let (dark, light) = all.split_at_mut(n);
            if dark[0] & 0xffffff != 0 || light[0] & 0xffffff != 0xffffff {
                return None;
            }
            let mut drew = false;
            for (black, white) in dark.iter_mut().zip(light) {
                let b = *black & 0xffffff;
                let w = *white & 0xffffff;
                let delta = (w & 255)
                    .saturating_sub(b & 255)
                    .min(((w >> 8) & 255).saturating_sub((b >> 8) & 255))
                    .min((w >> 16).saturating_sub(b >> 16));
                let alpha = 255 - delta;
                *black = b | (alpha << 24);
                drew |= alpha > 0;
            }
            drew.then_some(atlas)
        }
    }

    fn blit(&self, dc: HDC, rect: RECT, index: i32) -> bool {
        let side = self.side;
        let x = rect.left + (rect.right - rect.left - side) / 2;
        let y = rect.top + (rect.bottom - rect.top - side) / 2;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as _,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
        };
        unsafe {
            GdiAlphaBlend(
                dc,
                x,
                y,
                side,
                side,
                self.dc,
                (index % COLUMNS) * side,
                (index / COLUMNS) * side,
                side,
                side,
                blend,
            ) != 0
        }
    }
}

// windows-sys 0.59 omits these two interfaces. Only the original ABI from
// d2d1.h and dwrite.h is needed. Each object owns one COM reference.
type Obj = *mut c_void;
type Hr = i32;
struct Com(Obj);
impl Com {
    fn create(call: impl FnOnce(*mut Obj) -> Hr) -> Option<Self> {
        let mut p = null_mut();
        (call(&mut p) >= 0 && !p.is_null()).then(|| Self(p))
    }
    unsafe fn method(&self, index: usize) -> Obj {
        *(*self.0.cast::<*const Obj>()).add(index)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "system" fn(Obj) -> u32 =
                std::mem::transmute(self.method(2));
            release(self.0);
        }
    }
}

#[link(name = "d2d1")]
extern "system" {
    fn D2D1CreateFactory(kind: u32, iid: *const GUID, opts: *const c_void, out: *mut Obj) -> Hr;
}
#[link(name = "dwrite")]
extern "system" {
    fn DWriteCreateFactory(kind: u32, iid: *const GUID, out: *mut Obj) -> Hr;
}

#[repr(C)]
struct TargetProperties {
    kind: u32,
    format: u32,
    alpha_mode: u32,
    dpi_x: f32,
    dpi_y: f32,
    usage: u32,
    minimum_level: u32,
}

unsafe fn rasterize(dc: HDC, pixels: i32, side: i32, width: i32, height: i32) -> Option<()> {
    let d2d_iid = GUID::from_u128(0x06152247_6f50_465a_9245_118bfd3b6007);
    let write_iid = GUID::from_u128(0xb859ee5a_d838_4b5b_a2e8_1adc7d93db48);
    let d2d = Com::create(|out| D2D1CreateFactory(0, &d2d_iid, null(), out))?;
    let write = Com::create(|out| DWriteCreateFactory(0, &write_iid, out))?;
    let props = TargetProperties {
        kind: 1,
        format: 87,
        alpha_mode: 3, // SOFTWARE, B8G8R8A8_UNORM, IGNORE
        dpi_x: 96.,
        dpi_y: 96.,
        usage: 0,
        minimum_level: 0,
    };
    use std::mem::transmute;
    // ID2D1Factory::CreateDCRenderTarget and IDWriteFactory::CreateTextFormat.
    let make_target: unsafe extern "system" fn(Obj, *const TargetProperties, *mut Obj) -> Hr =
        transmute(d2d.method(16));
    let target = Com::create(|out| make_target(d2d.0, &props, out))?;
    let make_format: unsafe extern "system" fn(
        Obj,
        *const u16,
        Obj,
        u32,
        u32,
        u32,
        f32,
        *const u16,
        *mut Obj,
    ) -> Hr = transmute(write.method(15));
    let format = Com::create(|out| {
        make_format(
            write.0,
            w!("Segoe UI Emoji"),
            null_mut(),
            400,
            0,
            5,
            pixels as f32,
            w!("ru-RU"),
            out,
        )
    })?;
    // IDWriteTextFormat: horizontal center, paragraph center and no wrapping.
    for (slot, value) in [(3, 2), (4, 2), (5, 1)] {
        let set: unsafe extern "system" fn(Obj, u32) -> Hr = transmute(format.method(slot));
        if set(format.0, value) < 0 {
            return None;
        }
    }
    // ID2D1DCRenderTarget inherits ID2D1RenderTarget. Color and rect arguments
    // below are four consecutive floats (D2D1_COLOR_F / D2D1_RECT_F).
    let bind: unsafe extern "system" fn(Obj, HDC, *const RECT) -> Hr = transmute(target.method(57));
    let brush: unsafe extern "system" fn(Obj, *const f32, *const c_void, *mut Obj) -> Hr =
        transmute(target.method(8));
    let aa: unsafe extern "system" fn(Obj, u32) = transmute(target.method(34));
    let begin: unsafe extern "system" fn(Obj) = transmute(target.method(48));
    let clear: unsafe extern "system" fn(Obj, *const f32) = transmute(target.method(47));
    let draw: unsafe extern "system" fn(Obj, *const u16, u32, Obj, *const f32, Obj, u32, u32) =
        transmute(target.method(27));
    let end: unsafe extern "system" fn(Obj, *mut u64, *mut u64) -> Hr =
        transmute(target.method(49));
    let ink = [0.31, 0.43, 0.84, 1.0];
    let fg = Com::create(|out| brush(target.0, ink.as_ptr(), null(), out))?;
    aa(target.0, 2); // D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
    for (top, bg) in [(0, 0.0f32), (height, 1.0)] {
        let rect = RECT {
            left: 0,
            top,
            right: width,
            bottom: top + height,
        };
        if bind(target.0, dc, &rect) < 0 {
            return None;
        }
        begin(target.0);
        clear(target.0, [bg, bg, bg, 1.0].as_ptr());
        for (i, emoji) in EMOJI.iter().enumerate() {
            let x = (i as i32 % COLUMNS) * side;
            let y = (i as i32 / COLUMNS) * side;
            let rect = [x as f32, y as f32, (x + side) as f32, (y + side) as f32];
            let text = crate::wide(emoji.glyph);
            // D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP
            draw(
                target.0,
                text.as_ptr(),
                (text.len() - 1) as u32,
                format.0,
                rect.as_ptr(),
                fg.0,
                4 | 2,
                0,
            );
        }
        if end(target.0, null_mut(), null_mut()) < 0 {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unique_and_categorized() {
        let mut seen = std::collections::HashSet::new();
        for e in EMOJI {
            assert!(seen.insert(e.glyph) && e.category < CATEGORIES.len());
        }
        assert_eq!(filtered("", usize::MAX).len(), EMOJI.len());
        for category in 0..CATEGORIES.len() {
            let group = filtered("", category);
            assert!(!group.is_empty() && group.iter().all(|e| e.category == category));
        }
    }

    #[test]
    fn cross_category_and_unicode_search() {
        assert_eq!(filtered("ЗЕЛЁНОЕ сердце", 0)[0].glyph, "💚");
        assert_eq!(filtered("tHuMbS UP", 5)[0].glyph, "👍");
        assert_eq!(filtered("❤", 1)[0].glyph, "❤️");
        assert!(filtered("нет_такого_символа", 0).is_empty());
    }

    #[test]
    #[ignore = "requires a Windows graphics session with Direct2D"]
    fn offscreen_atlas() {
        assert!(Atlas::create(26).is_some());
    }
}
