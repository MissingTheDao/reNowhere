//! The names on the Settings pages (2026-12-23; the list perf04-settings-pages-list.md): at most three plain
//! words, each measured in the game's letters to end left of the value column. The old tabs keep their own labels (PortMenu::label),
//! which are the keys here. [English, French, German, Spanish, Italian, Dutch], the game's own order.

pub const PAGES: &[(&str, [&str; 6])] = &[
    ("Video", ["Video", "Vidéo", "Video", "Video", "Video", "Video"]),
    ("Controls", ["Controls", "Commandes", "Steuerung", "Controles", "Comandi", "Besturing"]),
    ("Sound", ["Sound", "Son", "Sound", "Sonido", "Sonoro", "Geluid"]),
    ("Graphics", ["Graphics", "Graphismes", "Grafik", "Gráficos", "Grafica", "Grafisch"]),
    ("Game fixes", ["Game fixes", "Corrections", "Korrekturen", "Correcciones", "Correzioni", "Correcties"]),
    ("Menus", ["Menus", "Menus", "Menüs", "Menús", "Menu", "Menu's"]),
    ("Advanced", ["Advanced", "Avancé", "Erweitert", "Avanzado", "Avanzate", "Geavanceerd"]),
];
pub const ROWS: &[(&str, [&str; 6])] = &[
    // Video
    ("Resolution", ["Resolution", "Résolution", "Auflösung", "Resolución", "Risoluzione", "Resolutie"]),
    ("Display", ["Display", "Affichage", "Anzeige", "Presentación", "Immagine", "Weergave"]),
    ("Frame rate", ["Frame rate", "Images/s", "Bildrate", "Fotogramas", "Fotogrammi", "Beeldsnelheid"]),
    ("Anti-aliasing", ["Anti-aliasing", "Anticrénelage", "Kantenglättung", "Antialiasing", "Antialiasing", "Anti-aliasing"]),
    ("Widescreen", ["Widescreen", "Écran large", "Breitbild", "Panorámico", "Panoramico", "Breedbeeld"]),
    ("HUD at edges", ["HUD at edges", "HUD aux bords", "HUD am Rand", "HUD en bordes", "HUD ai bordi", "HUD aan rand"]),
    // Controls
    ("Joystick", ["Joystick", "Joystick", "Joystick", "Joystick", "Joystick", "Joystick"]),
    ("Keyboard", ["Keyboard", "Clavier", "Tastatur", "Teclado", "Tastiera", "Toetsenbord"]),
    ("Button layout", ["Button layout", "Boutons", "Tastenbelegung", "Botones", "Tasti", "Knopindeling"]),
    ("Keep my button layout", ["Keep layout", "Garder boutons", "Belegung merken", "Guardar botones", "Mantieni tasti", "Indeling houden"]),
    ("Right stick camera", ["Camera stick", "Caméra au stick", "Kamera-Stick", "Cámara con stick", "Camera con stick", "Camerastick"]),
    ("Swap camera triggers", ["Swap camera", "Inverser caméra", "Kamera tauschen", "Invertir cámara", "Inverti camera", "Camera wisselen"]),
    ("Analog walk", ["Analog walk", "Marche au stick", "Analoges Gehen", "Andar analógico", "Passo analogico", "Analoog lopen"]),
    ("Mouse camera", ["Mouse camera", "Caméra souris", "Maus-Kamera", "Cámara ratón", "Camera col mouse", "Muiscamera"]),
    ("Mouse speed", ["Mouse speed", "Vitesse souris", "Maustempo", "Velocidad ratón", "Velocità mouse", "Muissnelheid"]),
    ("Invert mouse", ["Invert mouse", "Souris inversée", "Maus umkehren", "Invertir ratón", "Inverti mouse", "Muis omkeren"]),
    // Sound
    ("Music Volume", ["Music Volume", "Volume musique", "Musiklautstärke", "Volumen música", "Volume musica", "Muziekvolume"]),
    ("Sound FX", ["Sound FX", "Effets sonores", "Soundeffekte", "Efectos", "Effetti sonori", "Geluidseffecten"]),
    ("English speech", ["English voices", "Voix anglaises", "Englische Stimmen", "Voces en inglés", "Voci in inglese", "Engelse stemmen"]),
    // Graphics
    ("Preset", ["Preset", "Préréglage", "Voreinstellung", "Ajuste", "Preset", "Voorinstelling"]),
    ("Shadows", ["Shadows", "Ombres", "Schatten", "Sombras", "Ombre", "Schaduw"]),
    ("Draw distance", ["Draw distance", "Vue lointaine", "Sichtweite", "Distancia visual", "Distanza visiva", "Zichtafstand"]),
    ("Fog", ["Fog", "Brouillard", "Nebel", "Niebla", "Nebbia", "Mist"]),
    ("Fog distance", ["Fog distance", "Début brouillard", "Nebelabstand", "Distancia niebla", "Distanza nebbia", "Mistafstand"]),
    ("Texture pack", ["Texture pack", "Pack de textures", "Texturpaket", "Pack de texturas", "Pack di texture", "Texturepakket"]),
    // Game fixes
    ("Jump buffer", ["Easier jumps", "Sauts faciles", "Leichter springen", "Saltos fáciles", "Salti facili", "Betere sprong"]),
    ("Wider activation", ["Distant activity", "Activité au loin", "Fernaktivität", "Actividad lejana", "Attività lontana", "Verre activiteit"]),
    ("More actors", ["More characters", "Plus de figures", "Mehr Figuren", "Más personajes", "Più personaggi", "Meer figuren"]),
    ("Sound fixes", ["Fixed sounds", "Sons corrigés", "Tonkorrektur", "Sonido corregido", "Suoni corretti", "Geluid verbeterd"]),
    ("Right sound sides", ["Sound sides", "Côtés du son", "Tonseiten", "Lados sonido", "Lati del suono", "Geluidskanten"]),
    ("PS1 sound levels", ["Sound levels", "Niveaux du son", "Lautstärken", "Nivel sonidos", "Livelli suoni", "Geluidsniveaus"]),
    ("Music plays on", ["Music plays on", "Musique continue", "Musik geht weiter", "Música continua", "Musica continua", "Muziek gaat door"]),
    ("Hide stray objects", ["Hide stray objects", "Masquer objets isolés", "Lose Objekte weg", "Ocultar sueltos", "Nascondi isolati", "Losse objecten weg"]),
    ("Darker pause", ["Darker pause", "Pause sombre", "Dunklere Pause", "Pausa oscura", "Pausa scura", "Donkere pauze"]),
    ("Rumble", ["Rumble", "Vibrations", "Vibration", "Vibración", "Vibrazione", "Trillen"]),
    // Menus
    ("Letter shadow", ["Letter shadow", "Ombre lettres", "Schriftschatten", "Sombra letras", "Ombra lettere", "Letterschaduw"]),
    ("Button icons", ["Button icons", "Icônes boutons", "Tastensymbole", "Iconos botones", "Icone dei tasti", "Knopiconen"]),
    ("Icon style", ["Icon style", "Style des icônes", "Symbolstil", "Estilo de iconos", "Stile icone", "Icoonstijl"]),
    ("Loading Screens", ["Longer loading", "Chargement long", "Ladebild länger", "Carga más larga", "Attesa più lunga", "Laadbeeld langer"]),
    ("Pause in Background", ["Background pause", "Pause hors focus", "Pause inaktiv", "Pausa sin foco", "Pausa sfondo", "Pauze inactief"]),
    ("Language screen", ["Language choice", "Choix de langue", "Sprachauswahl", "Elegir idioma", "Scelta lingua", "Taalkeuze"]),
    ("New font: menus", ["New menu font", "Police des menus", "Neue Menüschrift", "Letra de menús", "Font dei menu", "Nieuw menufont"]),
    ("New font: game texts", ["New text font", "Police des textes", "Neue Textschrift", "Letra de textos", "Font dei testi", "Nieuw tekstfont"]),
    // Advanced
    ("BBLIT renderer", ["New renderer", "Nouveau rendu", "Neuer Renderer", "Render nuevo", "Nuovo renderer", "Nieuwe renderer"]),
    ("Smooth motion", ["Smooth motion", "Animation fluide", "Glatte Bewegung", "Mov. fluido", "Mov. fluido", "Vloeiend beeld"]),
    ("High resolution", ["Sharp picture", "Image nette", "Scharfes Bild", "Imagen nítida", "Immagine nitida", "Scherp beeld"]),
    ("Fade-in", ["Objects fade in", "Fondu des objets", "Sanft einblenden", "Aparición suave", "Comparsa lieve", "Zacht invoegen"]),
    ("Haze", ["Coloured haze", "Brume colorée", "Farbiger Dunst", "Calima de color", "Foschia colorata", "Gekleurde nevel"]),
    ("PS1 colours", ["PS1 colours", "Couleurs PS1", "PS1-Farben", "Colores PS1", "Colori PS1", "PS1-kleuren"]),
    ("PS1 brightness", ["PS1 brightness", "Luminosité PS1", "PS1-Helligkeit", "Brillo PS1", "Luminosità PS1", "PS1-helderheid"]),
    ("PS1 transparency", ["PS1 glows", "Lueurs PS1", "PS1-Leuchten", "Destellos PS1", "Bagliori PS1", "PS1-gloed"]),
    ("PS1 resolution", ["PS1 resolution", "Résolution PS1", "PS1-Auflösung", "Resolución PS1", "Risoluzione PS1", "PS1-resolutie"]),
    ("PS1 draw order", ["PS1 draw order", "Ordre PS1", "PS1-Reihenfolge", "Orden PS1", "Ordine PS1", "PS1-volgorde"]),
    ("Corrected HUD", ["PS1 HUD", "HUD PS1", "PS1-HUD", "HUD PS1", "HUD PS1", "PS1-HUD"]),
    ("New textures", ["Cleaner icons", "Icônes nettes", "Saubere Symbole", "Iconos limpios", "Icone pulite", "Nette iconen"]),
    ("Feet on the ground", ["Feet on ground", "Pieds au sol", "Füße am Boden", "Pies en suelo", "Piedi a terra", "Voeten op grond"]),
    ("Decals", ["Ground marks", "Marques au sol", "Bodenmarken", "Marcas del suelo", "Segni a terra", "Grondsporen"]),
    ("No pop-in", ["No missing walls", "Murs complets", "Ganze Wände", "Paredes enteras", "Pareti intere", "Hele muren"]),
    ("Whole quads", ["No split surfaces", "Surfaces entières", "Ganze Flächen", "Superficie entera", "Superfici intere", "Hele vlakken"]),
    ("Sky dome", ["Sky at back", "Ciel au fond", "Himmel hinten", "Cielo al fondo", "Cielo sul fondo", "Lucht achteraan"]),
    ("Title logo depth", ["Title logo", "Logo du titre", "Titellogo", "Logo del título", "Logo del titolo", "Titellogo"]),
    ("Perspective fix", ["Straight textures", "Textures droites", "Gerade Texturen", "Texturas rectas", "Texture dritte", "Rechte texturen"]),
    ("Glows on surfaces", ["Steady glows", "Lueurs stables", "Ruhiges Leuchten", "Brillo estable", "Bagliori stabili", "Stabiele gloed"]),
];

fn find(t: &'static [(&'static str, [&'static str; 6])], key: &'static str) -> &'static str {
    let l = crate::i18n::lang() as usize;
    t.iter().find(|(k, _)| *k == key).map_or_else(|| crate::i18n::tr(key), |(_, n)| n[if l < 6 { l } else { 0 }])
}
/// a page's name in the game's language
pub fn page(name: &'static str) -> &'static str { find(PAGES, name) }
/// a row's name in the game's language; `label` = its name on the old tabs
pub fn row(label: &'static str) -> &'static str { find(ROWS, label) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settingspages::{rows, sub_name, Build, SUBS};
    #[test]
    fn every_page_and_row_has_its_names() {
        let b = Build { europe: true, ps1_extras: false, release: true, english_game: false };
        let mut n = 0;
        for s in SUBS {
            assert!(PAGES.iter().any(|(k, _)| *k == sub_name(s)), "{s:?}");
            for it in rows(s, b).into_iter().chain((s == SUBS[0]).then_some(crate::portmenu::Item::Preset)) { let l = crate::portmenu::PortMenu::label(it); assert!(ROWS.iter().any(|(k, _)| *k == l), "{it:?}: no name for {l}"); n += 1; }
        }
        assert_eq!(n, ROWS.len(), "a name without a row, or a row twice");
        for (k, t) in PAGES.iter().chain(ROWS) { for x in t { assert!(!x.is_empty() && x.split(' ').count() <= 3, "{k}: {x:?}"); } }
    }
}
