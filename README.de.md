# Laravel Rust Meetings

Besprechungen für Laravel-for-Rust-Anwendungen: Huddles in einer Unterhaltung des Chats, geplante Besprechungen und
Anrufe, für Menschen, KI-Agenten und Gäste, auf einem Medienserver, den die Anwendung selbst betreibt, etwa LiveKit.

Dies ist ein Community-Paket. Es wird nicht von Laravel erstellt, gepflegt oder unterstützt.
English: [README.md](README.md)

Das Crate hält fest, wer sich wann trifft, wer teilnimmt, wer in der Lobby wartet und wer worin eingewilligt hat, als
Rust-API, als JSON-Routen mit ihren Kanälen und als MCP-Werkzeuge. Ton und Bild laufen live nie durch die Anwendung: Ein
Browser verbindet sich mit einem Token, das das Paket signiert, mit dem Medienserver, und der Medienserver meldet per
signiertem Webhook, wer kam und ging. Nur was er aufgenommen hat, kommt danach zur Anwendung, die es verschlüsselt
aufbewahrt und denen vorspielt, die es hören dürfen. Mit dem Feature `ui` bringt es auch seine Seiten mit: die Liste,
die Besprechung vor ihrem Raum, den Raum mit dem Chat der Besprechung daneben, die Lobby eines Gastes und die Teile, die
eine Anwendung in ihren Rahmen setzt.

Version 0.17.4. Als Produkt-Paket geht es nicht auf crates.io: Eine Anwendung nimmt ein Release über seinen Tag in
diesem Repository, und `Cargo.lock` hält seinen Commit fest. Es baut auf
[laravel-rust-chat](https://github.com/bastianhenneberg/laravel-rust-chat) auf, dessen Mitglieder und Unterhaltungen
es verwendet.

```toml
[dependencies.laravel-rust-meetings]
git = "https://github.com/bastianhenneberg/laravel-rust-meetings.git"
tag = "v0.17.4"
features = ["mcp", "ui"]
```

Sicherheitslücken meldest du wie in
[SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-meetings/blob/main/SECURITY.md) beschrieben.

## Besprechungen

Eine Besprechung ist eine von drei Arten, jede mit einem eigenen Raum auf dem Medienserver, zufällig benannt:

- Ein **Huddle** (`MeetingKind::Instant`) läuft in einer Unterhaltung des Chats: `start_huddle(conversation, member)`.
  Eine Unterhaltung hat höchstens ein laufendes Huddle; wer eines startet, während eines läuft, nimmt an diesem teil,
  wie viele auch im selben Moment starten. Ihre Mitglieder erfahren davon und nehmen teil, sobald sie beitreten.
- Eine **geplante Besprechung** hat einen Titel, eine Zeit nach Wahl, die Menschen und Agenten, die sie einlädt, den
  Datensatz der Anwendung, zu dem sie gehört (`Context`, etwa ein Projekt), und ob Gäste kommen dürfen:
  `schedule(member, NewMeeting::titled(title).at(starts, ends).with_members(…).of(context).letting_guests_in())`. Mit
  `allowing_recording()`, oder sobald eine Leitung es [nachträglich erlaubt](#aufnahme), dürfen ihre Leitenden sie
  aufnehmen.
- Ein **Anruf** klingelt `RING_SECONDS` (45 s) lang bei einem Menschen oder Agenten: `call(caller, callee)`. Wer
  angerufen wird, nimmt an oder lehnt ab (`answer_call`), oder tritt bei, was annimmt. Ein Anruf, den niemand annimmt,
  ist verpasst, und ein abgelehnter oder verpasster Anruf an eine Person endet, ebenso einer, an dem nur noch eine
  Person teilnimmt. Auflegen (`hang_up`), wie es das Verlassen des Raums tut, beendet einen Anruf zu zweit für beide;
  aus einem Anruf, zu dem mehr Personen eingeladen wurden, geht man nur aus dem Raum und kann zurück, bis er leer ist.

Wer eine Besprechung anlegt, leitet sie. Wer leitet, lädt ein (`invite`), nimmt Teilnehmende heraus (`remove`), lässt
Gäste ein und beendet die Besprechung (`end`); Teilnehmende gehen mit `remove` ihrer selbst. Eine Besprechung behält
mindestens eine leitende Person, solange andere teilnehmen. Wer `Moderate` [darf](#was-die-anwendung-beantwortet),
leitet jede Besprechung mit, an der er oder sie teilnimmt.

`join(meeting, account)` gibt die Adresse des Medienservers und ein Token für eine Minute (`JOIN_TOKEN_SECONDS`)
heraus, genug zum Verbinden: Der Medienserver prüft es nur dann und hält die Verbindung mit eigenen Tokens offen.
Jeder Beitritt öffnet den Raum mit den `RoomOptions` des Pakets, sobald seine Änderung festgeschrieben ist, was an
einem offenen Raum nichts ändert; ein Beitritt nach dem Ende antwortet `409`.

## Die Anrufliste

`calls_of(member, before)` listet die Anrufe eines Mitglieds, 50 je Seite mit einer Abfrage: wen es anrief oder wer es
anrief (`PlacedCall`), wann, und wie es für die angerufene Person ausging, außer ihr Konto ist weg. Ein verpasster Anruf
ist ungesehen, bis das Mitglied nachsieht: `unseen_missed_calls(member)` zählt sie für einen Menüeintrag, und
`see_missed_calls(member)` vermerkt sie als gesehen, was `MissedCallsSeen` den anderen Seiten des Mitglieds sagt.

Ein verpasster Anruf zwischen zwei Menschen steht auch in ihrer Direktunterhaltung im Chat. Das schreibt der Job
`NoteMissedCall`, nachdem der Anruf beendet ist, einmal. Lässt sich in den Chat nicht schreiben, endet der Anruf
trotzdem.

Was ein Mitglied für sich eingestellt hat, sagt `settings_of(member)`, und `change_settings` ändert es:
`MeetingSettings`, ob ein klingelnder Anruf einen Ton spielt, was er tut, bis es ihn abschaltet.

## Der Chat der Besprechung

Jede Besprechung hat eine Unterhaltung im Chat. Die eines Huddles ist die, in der er läuft. Eine geplante Besprechung
eröffnet beim Planen eine eigene Gruppe mit ihren Teilnehmenden; ein Anruf erst mit seiner ersten Nachricht
(`send_message`), benannt nach denen, die teilnehmen, damit Anrufe ohne Nachricht keine leeren Gruppen hinterlassen. Die
Gruppe folgt, wer eingeladen, herausgenommen wird oder geht, und bleibt nach dem Ende; Leitende ändern ihre Mitglieder
als Moderierende des Chats (`add_members_as_moderator`), ohne sie zu besitzen. Wer die Gruppe verlassen hat, behält
seinen Platz in der Besprechung, und deren Änderungen gehen weiter.

Ein Huddle, der startet, meldet sich bei den Mitgliedern seiner Unterhaltung, bei höchstens
`HUDDLE_ANNOUNCED_TO_AT_MOST` (200); eine größere Unterhaltung findet ihn beim nächsten Blick in der Liste dessen, was
läuft.

## Anwesende

Wer in einem Raum ist, ist ein `Attendee`: ein `Member` des Chats, `p:12` für einen Menschen oder `a:3` für einen
Agenten, oder ein Gast, `g:7`. Der Raum nennt sie so, damit die Meldungen des Medienservers sie wiederfinden. Ein
KI-Agent tritt mit eigenem Token als er selbst bei, über das MCP-Werkzeug `meeting_join_token`.

## Gäste und die Lobby

Wer eine Besprechung leitet, die Gäste einlässt, gibt einen Gastlink heraus (`POST /{meeting}/guest-link` oder das
MCP-Werkzeug), signiert und 1 bis 168 Stunden gültig, ohne Angabe 24. Ein Gast braucht kein Konto:

1. Der Link zeigt den Titel der Besprechung. Nach Ablauf antwortet er `410 Gone` mit `GUEST_LINK_EXPIRED`; ein
   veränderter Link antwortet `403`.
2. Der Gast gibt einen Namen an (`GuestName`: 1 bis 80 Zeichen, keine Steuerzeichen, nichts, was den Text umdreht),
   stimmt zu, dass Name, Ton und Bild geteilt werden, nachdem er den Datenschutzhinweis gelesen hat, falls es einen
   gibt, und wartet. Die Leitenden erfahren davon (`GuestWaiting`).
3. Eine leitende Person lässt ihn ein (`admit`) oder weist ihn ab (`turn_away`), was ihn auch aus dem Raum nimmt.
4. Der Gast fragt über eigene, für ihn signierte Adressen, 12 Stunden gültig, wo er steht, und holt sein Token.

Die Lobby gehört dem Paket, nicht dem Medienserver: Ein Gast bekommt ein Token für den Raum erst, wenn er eingelassen
wurde, so sieht ein Wartender nichts vom Raum, nicht einmal, wer da ist. Ein Gast darf Kamera und Mikrofon senden,
nicht seinen Bildschirm. Kein Token moderiert den Raum, auch keines der Leitung: Das Paket prüft, wer jemanden
herausnimmt oder die Besprechung beendet, und sagt es dem Medienserver selbst. So kann kein Browser den Hinweis auf eine
Aufnahme aus dem Raum nehmen.

## Einwilligungen

Wer aufgenommen oder mitgeschrieben wird, muss eingewilligt haben (§ 201 StGB; Art. 6 und 7 DSGVO). Alle Anwesenden
antworten für sich selbst, auch vor und nach der Besprechung: `give_consent` willigt ein, `withdraw_consent` lehnt ab
oder widerruft, wenn die Person eingewilligt hatte. Das Paket hält je Person, Besprechung und Art eine Zeile mit der
letzten Antwort (`ConsentAnswer`) und ihrer Zeit; ein Widerruf setzt eine Zeit und löscht nichts. Ein KI-Agent
antwortet für sich selbst, über die MCP-Werkzeuge, wie alle anderen.

Eine Besprechung, die ohne Aufnahme geplant wurde, hält keine Einwilligung in eine: `give_consent` lehnt sie ab (`403`,
`RECORDING_NOT_ALLOWED`), ebenso die Ankunft eines Gastes, der vorab einwilligt (`422` unter `recording` oder
`transcript`), was immer der Browser schickt. Nein sagen wird nie abgelehnt.

Die Abfrage nennt, was aufgenommen wird. Ihren Datenschutzhinweis verlinkt eine Anwendung dort und in der Lobby mit
`MeetingsServiceProvider::privacy_notice(url)`; ohne ihn zeigen die Seiten keinen Link.

## Aufnahme

Wer leitet, nimmt eine geplante Besprechung auf, die das erlaubt: `start_recording(meeting, account, records)` und
`stop_recording(meeting, account)`. Starten verlangt `Record`; beenden darf sie, wer leitet, auch ohne. Es läuft immer
nur eine Aufnahme: Ein zweiter Start antwortet mit `409` und sagt, wer die laufende gestartet hat. `Records` sagt, was
die Aufnahme behält: den Ton (`Records::Sound`), eine [Mitschrift](#mitschriften) (`Records::Transcript`) oder beides;
gefragt wird alle nur danach, und jede Art braucht ihre eigene Einwilligung. Eine Mitschrift braucht einen Transcriber;
ohne ihn antwortet die Bitte darum mit `409`.

Auch eine Besprechung, die ohne Aufnahme geplant wurde, lässt sich noch aufnehmen: `allow_recording(meeting, account)`,
als Leitung mit `Record`, vor dem Beginn oder während sie läuft. Das startet nichts, und alle werden wie immer nach
ihrer Einwilligung gefragt, auch wer schon vorher da war. `disallow_recording` nimmt es zurück, solange nichts
aufgenommen wurde; danach antwortet es mit `409`, bis jede Aufnahme und Mitschrift der Besprechung gelöscht ist, damit
alle, die sie hören, lesen oder widerrufen dürfen, sie noch finden. Alle Teilnehmenden erfahren davon
(`RecordingAllowed`).

**Anrufe und Huddles** werden nur aufgenommen, wo die Anwendung es sagt:

```rust,ignore
providers.add(MeetingsServiceProvider::on(livekit).keeping_recordings(store).recording_calls_and_huddles());
```

Dort leitet niemand. Wer teilnimmt, im Raum ist und `Record` darf, startet die Aufnahme; wer leitet oder `Record` darf,
beendet sie. Sie gehört, wer sie gestartet hat: Diese Person, und wer `ManageRecordings` darf, lädt sie und ihre
Mitschrift herunter, löscht sie und widerruft auf Wunsch die Einwilligung einer Person. Alle, die im Raum waren, während
sie lief, hören und lesen sie; wer anrief oder das Huddle startete, aber nicht dabei war, nicht. Ein Anruf oder Huddle,
der vor dem Einschalten begann, bleibt ohne Aufnahme. Der Datenschutzhinweis der Anwendung sollte es vorher sagen.

- **Nur wer eingewilligt hat, wird aufgenommen.** Jede Person hat eine eigene Spur, und eine Spur verlangt ein
  `Consented`, das nur das Paket macht, aus einer Einwilligung, die jetzt gilt; auch die Tabelle der Spuren verweist
  auf sie. Wer nicht geantwortet hat, wird nicht aufgenommen und nimmt trotzdem teil. Trägt ein Mikrofon die Stimmen
  anderer mit, sind sie mit auf der Spur: Die Abfrage sagt, dass alles aufgenommen wird, was das Mikrofon hört.
- **Alle sehen es zuerst.** Das Paket schreibt in den Raum, dass er aufgenommen wird und wer (`RoomNotice`), und startet
  eine Spur erst, wenn der Medienserver das angenommen hat. Die Metadaten des Raums erreichen auch Gäste, zu denen kein
  Kanal der Anwendung führt.
- **Ein Widerruf stoppt die eigene Spur** und löscht jede Spur der Person in dieser Besprechung, auch die schon
  beendeten: Datei, Schlüssel und Zeile; was von einer Aufnahme bleibt, wird neu gemischt. Die Leitung, bei Anrufen und
  Huddles wer sie aufgenommen hat, oder wer `ManageRecordings` darf, widerruft auf Wunsch einer Person, etwa eines
  Gastes nach der Besprechung, und das Protokoll hält fest, wer es tat. Jede Antwort steht in `meeting_consent_answers`,
  von wem und wann.
- **Gehen, herausgenommen oder abgewiesen werden, das Ende der Besprechung und ein leerer Raum** stoppen, was sie
  betrifft, ebenso [ein gelöschtes Konto](#gelöschte-konten).
- **Stoppen wartet auf nichts.** Ein Hinweis, der sich im Raum nicht zeigen lässt, verhindert, dass eine Spur startet,
  nie, dass sie stoppt. Eine Spur, die weniger als eine Sekunde nach ihrem Start gestoppt wird, etwa weil die
  Einwilligung in die Mitschrift Augenblicke nach der in die Aufnahme kommt, endet leer: Der Medienserver hatte noch
  nichts von ihr geschrieben, also fehlt der Aufnahme kein Teil. Eine Spur, die der Medienserver von sich aus abbricht,
  fehlt, wie kurz sie auch lief, ebenso eine, die er weiter aufnahm, weil ihr Stopp scheiterte oder sie wieder gewollt
  war.

Was aufgenommen werden soll, steht in der Datenbank, und der Job `SyncRecording` gleicht den Medienserver nach jeder
Änderung daran an. Der Job `SweepRecordings` tut dasselbe alle fünf Minuten für jede laufende Aufnahme und offene Spur,
sodass ein Webhook, der nie kam, keine offen lässt: Eine Spur, die der Medienserver nicht mehr aufnimmt, ist beendet;
eine, zu der er nie geantwortet hat, wird nach einer Minute erneut angefragt; und eine, die einen Tag nach dem Ende
ihrer Aufnahme noch offen ist, ist gescheitert. Jede Anfrage ist eine Zeile mit eigenem Dateinamen, auch eine, deren
Antwort verloren ging: Der Medienserver kann die Datei trotzdem geschrieben haben, und ein Widerruf löscht sie wie die
anderen.

Lehnt der Medienserver eine Spur ab oder ist er nicht erreichbar, scheitert der Job nicht: Die Spur wartet und wird nach
einer, zwei, fünf und dann alle fünfzehn Minuten erneut angefragt, in derselben Zeile und unter demselben Dateinamen.
Der Raum sagt, dass die Aufnahme gestört ist, die Leitenden und die Person, die sie gestartet hat, erfahren es einmal
(`RecordingUnavailable`) und noch einmal, sobald wieder aufgenommen wird (`RecordingResumed`). Eine Aufnahme, die der
Medienserver eine Minute nach ihrem Start noch als laufend führt, deren Aufnehmer aber nicht mehr im Raum ist, ist mit
ihrem Prozess gestorben: Ihre Spur endet, und der nächste Lauf nimmt die Person in einer neuen auf. Lass neben dem
Queue-Worker den Scheduler laufen (`schedule:run` oder `schedule:work`).

Bei LiveKit nimmt dessen Dienst Egress auf: `LiveKit::recording_into(folder)` nennt den Ordner, wie Egress ihn sieht,
und jede Spur wird darin eine Ogg-Datei mit zufälligem Namen. Ohne `recording_into` oder ohne
[einen Ort für die Aufnahmen](#aufnahmen-aufbewahren) antwortet `start_recording` mit `409`, keine Besprechung lässt
sich mit erlaubter Aufnahme planen (`422` unter `allows_recording`), und die Seiten bieten keine Aufnahme an. Ein
anderer Medienserver setzt die Methoden des Traits zum Aufnehmen um, die von sich aus sagen, dass er es nicht kann.

Vor jedem Neustart von Egress läuft `meetings:recordings-drain`: Es stoppt jede Spur, wartet bis zu einer Minute
(`--wait`), bis Egress ihre Dateien fertig geschrieben hat, und hält neue Spuren zwei Minuten zurück; so lange sagen die
Räume, dass die Aufnahme gestört ist. Die Läufe danach nehmen alle, die eingewilligt haben, wieder auf, in neuen Spuren
derselben Aufnahmen.

Eine aufgenommene Besprechung lässt sich nicht aus der Datenbank löschen, solange es ihre Aufnahmen gibt
(`ON DELETE RESTRICT`), damit keine Datei die Zeile verliert, die sagt, wem sie gehört. Das Paket selbst löscht eine
Besprechung nur, wenn das Konto der letzten teilnehmenden Person gelöscht ist, und nie eine aufgenommene.

## Aufnahmen aufbewahren

`MeetingsServiceProvider::keeping_recordings(RecordingStore::new(inbox, store))` nennt zwei lokale Disks des
Dateisystems der Anwendung: `inbox`, den Ordner, in den der Medienserver schreibt, und `store`, wo die Aufnahmen
liegen. Beide müssen lokal sein, weil der Medienserver Dateien schreibt und ein Player an jeder Stelle liest; sonst
startet die Anwendung nicht. Ohne `keeping_recordings` wird nichts aufgenommen.

Die beiden Disks gehören allein den Aufnahmen: Gib jeder einen eigenen Ordner, keine Disk, auf der die Anwendung
andere Dateien hat. Die tägliche Bereinigung löscht, was wie eine Aufnahme heißt und von keiner Zeile mehr gehalten
wird, sobald es eine Stunde alt ist (eine Spurdatei `<token>.ogg` im Eingang, `<aufnahme>/….sealed` oder `.partial`
in der Ablage), und lässt alles andere liegen. Zwei Disks, die sich einen Ordner teilen oder von denen eine in der
anderen liegt, halten die Anwendung beim Start an.

```rust,ignore
let store = RecordingStore::new("meeting-inbox", "meeting-recordings").kept_for(RetentionDays::new(30)?);
providers.add(MeetingsServiceProvider::on(livekit).keeping_recordings(store));
```

- **Verschlüsselt auf der Platte.** Ist eine Spur beendet, versiegelt der Job `StoreRecordings` ihre Datei mit einem
  eigenen Schlüssel und löscht die unverschlüsselte: AES-256-GCM in der STREAM-Konstruktion (aead-stream von
  RustCrypto), in Blöcken von 64 KiB, damit ein Player an jeder Stelle liest und ein geänderter, vertauschter oder
  fehlender Block abgewiesen wird. Der Schlüssel liegt in der Datenbank, verschlüsselt mit dem `APP_KEY` der Anwendung.
  Eine Datei, die noch nicht da ist, holt der nächste Durchlauf von `SweepRecordings`; ist sie zwei Minuten nach dem
  Ende ihrer Spur noch nicht gekommen, gilt sie als verloren, und die Leitenden erfahren es (`TrackLost`); kommt sie
  doch noch, verwahrt sie der Sweep dann. Eine leere Datei zählt wie keine und wird gelöscht, sobald ihre Spur als
  verloren gilt. Eine Spur, die ffmpeg nicht lesen kann, gilt beim Mischen als verloren: Ihre Datei wird gelöscht, und
  die anderen werden ohne sie gemischt. Ebenso eine, deren Siegel auf der Platte gebrochen ist, ohne weiteren Versuch,
  doch ihre Datei bleibt, bis ihre Aufnahme gelöscht wird, damit sich die Platte untersuchen lässt. Kein Job stellt sich
  selbst wieder ein, damit eine Anwendung mit der Warteschlange `sync` nicht in einer Schleife wartet. Laufen zwei Jobs
  zugleich, versiegelt jeder in eine eigene Datei, und nur der, der die Spur noch wartend findet, behält sie. Was ein
  abgestürzter Lauf liegen lässt, unverschlüsselt oder versiegelt, löscht die tägliche Bereinigung, sobald es eine
  Stunde alt ist.
- **Eine Mischung zum Anhören.** Sind alle Spuren einer Aufnahme verwahrt, mischt ffmpeg sie, jede zu ihrer Startzeit,
  zu einer Ogg-Opus-Datei (64 kbit/s, mono), versiegelt wie die Spuren. `mixing_with(path)` nennt das Programm; die
  Mischung läuft in einem Ordner, den nur die Anwendung lesen darf und der danach gelöscht wird. Ein Widerruf mischt
  neu.
- **Wer sie hört.** Die Leitung einer geplanten Besprechung, und wer `ManageRecordings` darf, jede Aufnahme;
  Teilnehmende nur die, bei denen sie im Raum waren, während sie lief, samt den Stimmen der anderen, die eingewilligt
  haben. Wer nur vor dem Start da war oder nie kam, hört nichts. `GET /{meeting}/recordings/{recording}/audio`
  beantwortet einzelne Byte-Bereiche (RFC 9110: `206`, `416`), prüft vor jedem Lesen Recht und Aufnahme und wird nie
  zwischengespeichert; `?download=1` ist für diese Leitung und die Verwaltung, bei Anruf und Huddle für die Person, die
  sie gestartet hat. Das Event `RecordingAccessed` sagt dem Protokoll, wer anhörte oder herunterlud.
- **Rechtzeitig gelöscht.** `RecordingStore::kept_for` (`RetentionDays`, 1 bis 365, ohne Angabe 30) nach ihrem Ende
  löscht der Job `PruneRecordings` eine Aufnahme mit jeder Datei und Zeile (`RecordingDeleted`), täglich. Wer
  sie herunterladen darf, löscht sie früher; eine laufende muss erst beendet werden (`409`).
- **Der `APP_KEY`.** Schlüssel, die mit einem Schlüssel aus `APP_PREVIOUS_KEYS` versiegelt wurden, öffnen weiter:
  Behalte den alten Schlüssel dort, solange Aufnahmen aufbewahrt werden. Ohne ihn sind die Aufnahmen nicht mehr lesbar.

## Gelöschte Konten

Wo immer die Anwendung ein Konto löscht, das einer Person oder eines Agenten, stößt sie in derselben Transaktion den Job
`ForgetMember` an, wie den des Chats:

```rust,ignore
laravel_rust_meetings::ForgetMember::new(Member::Person(user.id)).dispatch().await?;
```

Das zählt wie ein Widerruf jeder Einwilligung: Die Spuren des Mitglieds stoppen, keine startet neu, und alles, was von
ihm aufgenommen wurde, wird gelöscht, auch in beendeten Besprechungen. Das kommt in jeder Besprechung zuerst und bleibt
bestehen, auch wenn das Weitere scheitert. Es verlässt jede Besprechung, und der Medienserver nimmt es aus einem Raum,
in dem es gerade ist. War es die letzte Leitung, übernimmt der zuerst eingeladene Mensch, ein Agent nur, wenn kein
Mensch mehr übrig ist (`HostReplaced`). Eine Besprechung, in der niemand mehr übrig ist, endet und wird mit ihren Gästen
gelöscht (`MeetingDeleted`). Eine aufgenommene geht mit ihren Aufnahmen, deren Dateien, ihren Mitschriften und
Einwilligungen beim nächsten Aufräumen, das `ForgetMember` gleich anstößt: Niemand, der teilnahm, ist mehr da. Bis dahin
kann sie noch hören und lesen, wer Aufnahmen verwalten darf. Eine Spur, die der Medienserver noch schreibt oder die noch
auf ihre Mitschrift wartet, hält das bis zu einem späteren täglichen Aufräumen auf. In einer Besprechung, in der noch
jemand ist, bleiben die Zeilen der Einwilligungen als Nachweis, wann sie gegeben und widerrufen wurden, mit dem
Schlüssel eines Kontos, das es nicht mehr gibt, und ohne Namen. Eine offene Besprechung, die das Mitglied angelegt und
als Letztes verlassen hat, geht ebenfalls, und auch, was es für sich eingestellt hat.

## Wer nicht mehr in Besprechungen darf

Wer in Besprechungen darf, entscheidet die Antwort der Anwendung auf `MeetingDirectory::admitted`: ein eingeschaltetes
Konto mit dem Recht, solange die Anwendung Besprechungen eingeschaltet hat. Das Paket merkt sich davon keine Kopie. Wo
immer die Antwort zu Nein werden kann, reiht die Anwendung in derselben Transaktion `RecheckRooms` ein:

```rust,ignore
// Ein Konto wird abgeschaltet oder verliert das Recht, das einer Person oder eines Agenten.
RecheckRooms::of(Member::Person(user.id)).dispatch().await?;
// Eine Rolle verliert das Recht, oder die Anwendung schaltet Besprechungen aus.
RecheckRooms::everyone().dispatch().await?;
```

Wer abgemeldet wird oder sein Recht verliert, bleibt trotzdem im laufenden Gespräch: Der Medienserver hält eine
Verbindung mit seinen eigenen Tokens offen. Der Job nimmt das Mitglied aus jedem Raum, sobald die Änderung gespeichert
ist. Ein Medienserver, der nicht erreichbar ist, hält so nichts auf:

- Ein Anruf, der bei dem Mitglied klingelt, gilt als verpasst. Ein Anruf endet, sobald höchstens ein Mitglied
  übrig ist, das noch darf.
- Jede andere Besprechung geht ohne es weiter. Könnte sie sonst niemand leiten, auch vor ihrem Beginn, leitet sie auch
  der zuerst eingeladene Mensch (`HostReplaced`).
- Eine laufende Besprechung endet, sobald niemand der Teilnehmenden mehr in Besprechungen darf, und ihre Gäste gehen mit.
  Das geschieht mit allen, wenn Besprechungen ausgeschaltet werden, und auch, wenn eine Rolle versehentlich geändert
  wird, die alle in der Besprechung haben: Sie öffnet sich nicht wieder und muss neu geplant werden.

`RecheckRooms::everyone()` sieht die offenen Besprechungen an und kostet deshalb bei einer Rolle mit zehn Menschen so
viel wie bei einer mit tausend; eigene Anweisungen braucht nur, wer einen Raum oder einen klingelnden Anruf verlässt.
Für jedes Mitglied, das eine weiterlaufende Besprechung verlassen muss, bekommt der Medienserver einen Job
(`TellMediaServer`), auch wenn er es nie im Raum gemeldet hat: Eine Meldung kann verloren gehen.

Gelöscht wird nichts: Platz, Rolle, Anrufe, Einwilligungen und Aufnahmen sind noch da, wenn das Mitglied wieder darf,
und dafür braucht es keinen Aufruf. Zu einer Besprechung, die noch nicht begonnen hat, bleibt es eingeladen.

Grenzen:

- `join` fragt `admitted` nicht: Die Routen und Werkzeuge des Pakets fragen vorher `MeetingAccount::may`, und das sollte
  auch Code der Anwendung tun, der es aufruft. Wer mit einem Token von vorher in einen Raum kommt, wird wieder
  herausgenommen, sobald der Medienserver es meldet, nach etwa einer Sekunde.
- Wer wieder darf, bevor der Job lief, bleibt in seinem Raum: Es zählt die Antwort, wenn der Job läuft.
- Der Medienserver wird fünfmal gefragt, über gut vier Minuten. Ist er länger nicht erreichbar, scheitert der Job
  `TellMediaServer`, und das Mitglied bleibt im Raum, bis der Job erneut läuft oder die Besprechung endet.
- Waren alle einer Besprechung, die noch nicht begonnen hat, zugleich draußen und kommt nur jemand ohne Leitung zurück,
  leitet sie niemand, bis eine Leitung zurück ist oder `RecheckRooms` erneut läuft.

## Die Frist einer Besprechung

`keeping_meetings_for(RetentionDays)`, von sich aus ein Jahr nach dem Ende einer Besprechung, vergisst der tägliche Job
`PruneMeetings` sie. Eine geplante Besprechung, die nie begann, endete, als ihre Zeit verstrich, ein Huddle oder Anruf
spätestens einen Tag nach seinem Beginn ([`SweepMeetings`](#der-medienserver)). Die Frist einer beendeten Besprechung,
an der niemand mehr teilnimmt, ist sofort um, und mit ihr die ihrer Aufnahmen und Mitschriften: `PruneRecordings`,
`PruneTranscripts` und `PruneMeetings` löschen sie bei ihrem nächsten Lauf:

- Ihre Gäste gehen, mit ihren Namen, und wann jemand in ihren Raum kam und ihn verließ (`AttendanceExpired`).
- Die Besprechung geht mit allen, die teilnahmen, und jeder Einwilligung und Antwort, sobald keine ihrer Aufnahmen und
  Mitschriften mehr übrig ist (`MeetingDeleted` mit `expired`). Eine Einwilligung ist der Nachweis dessen, was mit ihr
  aufbewahrt wird, und bleibt deshalb so lange wie das: über die Frist der Besprechung hinaus nur, solange Ton noch
  darauf wartet, aufgeschrieben zu werden, oder wenn die Anwendung Besprechungen kürzer aufbewahrt als Mitschriften.

Die Einwilligung eines Gastes, dessen Name schon ging, kann die Leitung weiter für ihn widerrufen
(`withdraw_consent_for`), solange sie bleibt; welcher Gast es war, sieht sie dann nicht mehr. Die Ereignisse tragen nur
den Schlüssel der Besprechung.

## Nach dem Zurückspielen einer Sicherung

Eine Sicherung, die älter ist als die Datenbank, bringt zurück, was seitdem gelöscht oder widerrufen wurde. Was wegen
seiner Frist gelöscht wurde, und jede Aufnahmedatei, die keine Zeile mehr kennt, löschen die täglichen Jobs erneut. Für
den Rest ist das Protokoll der Anwendung der Beleg: `erase_again(Erasure, logged_at)` widerruft eine Einwilligung erneut
(`ConsentChanged`) oder löscht eine Aufnahme oder Mitschrift erneut (`RecordingDeleted`, `TranscriptDeleted`), ohne
jemanden, der es tat. Es antwortet `Erased::Already`, wenn nichts mehr zu tun ist, und `Erased::Newer` ohne Änderung,
wenn das Vorhandene nach dem Eintrag des Protokolls kam: eine Aufnahme oder Mitschrift, die später begann, unter einem
Schlüssel, den die Sicherung neu vergab, oder eine seitdem wieder gegebene Einwilligung. Eine Aufnahme, die noch läuft,
antwortet `409`, bis sie endet. Ein gelöschtes Konto löscht die Anwendung erneut, und `ForgetMember` folgt.

Erneut getan wird nur, was ging, nicht, was seitdem gegeben wurde. Wer nach der Sicherung eine Einwilligung widerrief
und sie später wieder gab, findet sie widerrufen: Die Zeile der Sicherung ist älter als der Widerruf, und die seitdem
gegebene Einwilligung ist nicht in ihr. Er gibt sie noch einmal.

## Mitschriften

`MeetingsServiceProvider::transcribe_with(transcriber)` schreibt auf, was Anwesende sagen, die in eine Mitschrift
eingewilligt haben, mit einem Spracherkennungsdienst, den die Anwendung selbst betreibt, etwa einem eigenen
Whisper-Server: Ein `Transcriber` bekommt den Ton einer Spur und antwortet mit ihren Segmenten als Strom. Sonst verlässt
nichts die Anwendung. Ohne Transcriber fragt keine Aufnahme nach einer Mitschrift, und die Seiten bieten keine an.

- **Eine Spur je Person, wie beim Ton.** Eine Spur trägt die Einwilligung in die Mitschrift, mit der sie begann; eine
  Spur, nach der nur eine Mitschrift fragte, wird nie gemischt und gelöscht, sobald sie aufgeschrieben ist. Ändert
  jemand seine Einwilligungen, stoppt seine Spur, und die nächste nimmt auf, worin die Person jetzt einwilligt.
- **Im Hintergrund.** Sobald eine Spur gesichert ist, schreibt der Job `TranscribeTrack` auf der Queue `transcripts` sie
  auf, ein Job je Spur: Lass für diese Queue einen Worker laufen, sonst entsteht keine Mitschrift. Er sichert, was er
  schrieb, in Blöcken von 20 Segmenten oder 30 Sekunden und macht nach einem Absturz dort weiter, wo er war, ohne eine
  Zeile doppelt. Ein beschäftigter Dienst (`TranscriberError::Busy`) stellt den Job zurück, ohne dass das als Fehlschlag
  zählt; Ton, den er nicht lesen kann (`Unreadable`), lässt diesen Teil fehlen, und die Mitschrift sagt das, ebenso
  eine Spur, die fünfmal scheiterte: Sie verbraucht ihre eigenen Versuche, und die anderen werden trotzdem
  aufgeschrieben. Der Sweep reiht wieder ein, was ein Lauf sechs Stunden warten ließ. Eine Spur, deren Datei kam,
  nachdem sie als verloren galt, wird doch noch aufgeschrieben und fehlt dann nicht mehr.
- **Ein Gespräch.** Die Zeilen aller Spuren einer Aufnahme lesen sich als eines, jede zu ihrer Zeit ab Beginn der
  Aufnahme, unter dem Namen dessen, der sie sagte (`Speaker`), in einer Mitschrift je Aufnahme (`Transcript`). Sie ist
  fertig, sobald kein Teil mehr darauf wartet, aufgeschrieben zu werden, ob er aufgeschrieben, aufgegeben oder
  widerrufen wurde (`TranscriptReady`). Eine Aufnahme, die gelöscht wird, bevor jeder Teil aufgeschrieben ist, lässt
  diese Teile fehlen; die Mitschrift bleibt.
- **Wer sie liest.** Die Leitung einer geplanten Besprechung, wer `ManageRecordings` darf, und wer im Raum war, während
  sie lief, und noch teilnimmt, wie beim Ton: Wer aus der Besprechung herausgenommen wird, findet nichts mehr davon,
  auch nicht in einer Suche. `transcripts_of`, `read_transcript` mit einer Suche darin und `transcript_text`, der Text
  zum Herunterladen, eine Zeile je `[hh:mm:ss] Name: Worte`. `search_transcripts` durchsucht jede Mitschrift, die das
  Konto lesen darf, im Volltext auf PostgreSQL (Deutsch), MySQL und MariaDB. Jedes Lesen, Herunterladen und Suchen
  erfährt das Protokoll (`TranscriptAccessed`): eine Suche einmal je Mitschrift, in der sie Zeilen fand, ohne das
  Gesuchte.
- **Ein Widerruf löscht die Zeilen** der Person, die widerrief, in dieser Besprechung, sofort und auch in einem Lauf,
  der gerade schreibt (`TranscriptLinesDeleted`); ein Widerruf des Tons lässt die Mitschrift in Ruhe. Ein gelöschtes
  Konto nimmt seine Zeilen mit.
- **Rechtzeitig gelöscht.** `keeping_transcripts_for(RetentionDays)`, von sich aus ein Jahr nach dem Ende der Aufnahme,
  löscht der tägliche Job `PruneTranscripts` eine Mitschrift mit ihren Zeilen (`TranscriptDeleted`); die Leitung, bei
  Anruf und Huddle wer sie gestartet hat, oder wer verwaltet, löscht sie früher, sobald ihre Aufnahme beendet ist
  (`delete_transcript`, vorher `409`). Ton, der noch darauf wartet, aufgeschrieben zu werden, überdauert seine eigene
  Frist, bis er es ist.

## Der Medienserver

`MediaServer` ist der Medienserver, wie das Paket ihn braucht: Beitritts-Tokens, Räume öffnen, leeren und schließen,
welche davon offen sind, [aufnehmen](#aufnahme) und seine Webhooks lesen. Das Paket bringt `LiveKit` mit, das offene
Protokoll von LiveKit auf einem Server, den die Anwendung betreibt; nichts von LiveKit Cloud. Jeder andere Medienserver
ist ein Typ der Anwendung, der das Trait umsetzt.

```rust
use laravel_rust_chat::ChatServiceProvider;
use laravel_rust_meetings::{ApiSecret, LiveKit, MeetingsServiceProvider};

let secret = ApiSecret::new(std::env::var("LIVEKIT_API_SECRET")?);
let livekit = LiveKit::new("wss://media.example.com", "meetings", secret)?;
providers.add(ChatServiceProvider::new());
providers.add(MeetingsServiceProvider::on(livekit).directory(Directory));
```

Die Beitritts-Tokens von LiveKit und die Tokens seines Raumdienstes sind JSON Web Tokens (RFC 7519), mit HS256 durch
das Geheimnis des API-Schlüssels signiert, das die Anwendung nie verlässt. LiveKit hat keine Webhooks je Raum: Seine
Konfiguration nennt eine Adresse für alle, signiert mit einem seiner Schlüssel, den die Anwendung dem Paket gibt:

```yaml
webhook:
  api_key: meetings
  urls:
    - https://app.example.com/meetings/webhooks/media
room:
  auto_create: false
```

Ton und Bild schicken die Browser selbst an LiveKit, über UDP: Öffne dessen Portbereich, 50000 bis 60000, wenn die
Konfiguration keinen anderen nennt. Wo ein Netz UDP sperrt, weichen sie auf TCP an Port 7881 aus (`rtc.tcp_port`), und
LiveKits eigener TURN-Server an Port 5349 (`turn.tls_port`) trägt sie über TLS. Wer in einem Netz sitzt, das nur
Webseiten zulässt, erreicht keinen der drei: Der Raum sagt das und dass ein anderes Netz helfen kann.

Mit `auto_create: false` öffnet LiveKit nur die Räume, die das Paket öffnet; ein aufbewahrtes Token öffnet dann den
Raum einer beendeten Besprechung nicht wieder. Ein Webhook kommt nur mit einem Token dieses Schlüssels durch, das
weder abgelaufen noch zu früh ist und dessen Claim `sha256` der SHA-256 des mitgeschickten Bodys ist; alles
andere antwortet `401` und ändert nichts. Eine Meldung kommt einmal oder öfter: Wer kam, wer ging und dass ein Raum
schloss, wird einmal festgehalten, und ein geschlossener Raum beendet seinen Anruf oder Huddle. Eine geplante
Besprechung bleibt offen, wenn ihr Raum leer ist: Wer herausfällt, auch alle auf einmal, kommt in dieselbe Besprechung
zurück. Der Job `EndScheduled`, mit ihrem Start eingeplant, beendet sie und schließt ihren Raum `KEPT_OPEN_MINUTES` (60)
nach ihrem geplanten Ende, ohne Ende einen Tag nach ihrem geplanten Beginn, und nie bevor sie so lange lief; ein Lauf,
der zu früh kommt, etwa auf einem Worker mit nachgehender Uhr, stellt sich bis dahin zurück in die Queue. Wer ohne
Platz in der
Besprechung in den Raum kommt, herausgenommen, abgewiesen oder nie eingelassen, wird wieder herausgenommen, und ein
Raum, der sich für eine beendete Besprechung öffnet, wird wieder geschlossen.

Eine geplante Besprechung beginnt höchstens `MAX_MONTHS_AHEAD` (12) Monate, nachdem sie geplant wurde, und endet
höchstens `MAX_MEETING_HOURS` (24) Stunden nach ihrem Beginn: Wer darüber hinaus plant, bekommt `422` unter
`starts_at` oder `ends_at` (`STARTS_TOO_LATE`, `LASTS_TOO_LONG`), über die Routen wie über die Werkzeuge, damit ein
Vertipper im Jahr ihre Gäste nicht für Jahrzehnte hält. Eine Besprechung mit einer Zeit darüber hinaus, geplant vor
diesen Grenzen oder auf anderem Weg geschrieben, hält sie trotzdem ein: Ihr Beginn zählt höchstens zwölf Monate nach
ihrer Planung, ihr Ende höchstens einen Tag nach ihrem Beginn.

Jede Besprechung endet, auch wenn niemand sie beendet und eine Meldung verloren geht. Der Job `SweepMeetings` läuft
jede Minute:

- Eine geplante Besprechung, die nie begann, endet, als ihre Zeit verstrich. Ihre Frist zählt ab da
  ([Die Frist einer Besprechung](#die-frist-einer-besprechung)). Das ist ihr geplantes Ende, ohne Ende einen Tag nach
  ihrem geplanten Beginn, und ohne geplante Zeit `UNTOUCHED_DAYS` (30) Tage, nachdem zuletzt etwas mit ihr geschah:
  ein Gastlink wurde ausgegeben, ein Gast kam an, wurde hereingelassen oder abgewiesen, jemand wurde eingeladen,
  herausgenommen oder trat bei. Ab diesem Moment tritt niemand mehr bei und kein Gast kommt mehr an (`409`), auch bevor
  der Job vorbeikam, und kein Gastlink wird mehr ausgegeben, der sie offen hielte. Ein Gastlink gilt höchstens eine
  Woche, bis dahin ist also jeder abgelaufen.
- Eine, die begann, endet wie mit `EndScheduled`, falls dieser Job verloren ging.
- Ein Huddle oder Anruf endet `HUDDLE_OR_CALL_HOURS` (24) Stunden nach seinem Beginn: Sein Raum schließt, und wer noch
  darin ist, wird herausgenommen. Ab diesem Moment tritt niemand mehr bei. Er endete, als der Job ihn beendete, denn
  bis dahin waren alle darin.
- Ein Huddle oder Anruf, dem `ROOM_ASKED_AFTER_MINUTES` (10) Minuten lang niemand beitrat und zu dem niemand
  eingeladen wurde, endet, sobald der Medienserver seinen Raum nicht mehr hat, als hätte er gemeldet, dass der Raum
  schloss. Gefragt wird einmal je Lauf, für alle auf einmal (`MediaServer::open_rooms`). Unter der Sperre der
  Besprechung sieht der Job noch einmal nach: Wer seither beitrat, behält sie, auch wenn sein Beitritt den Raum noch
  nicht geöffnet hat, und ein Raum, den der Medienserver wieder hat, behält sie auch. Solange er nicht antworten kann,
  endet nichts; der Fehler wird ohne die Räume gemeldet.

Was eine Änderung für ihren Raum bedeutet, ihn schließen oder jemanden herausnehmen, sagt das Paket dem Medienserver
in einem Job der Warteschlange (`TellMediaServer`), nachdem die Änderung festgeschrieben ist: Die Anfrage wartet nicht
darauf, und ein Medienserver, der kurz nicht erreichbar ist, wird erneut gefragt. Einen Anruf, der ausklingelt,
markiert der Job `MarkMissed` als verpasst. Lass einen Queue-Worker laufen.

Der Client im Browser, livekit-client, schickt sein Beitritts-Token in der Query der WebSocket-Adresse (`access_token`).
Lass den Proxy vor LiveKit seine Anfragen ohne Query protokollieren, oder mit herausgeschnittenem Token, wie bei
signierten Links: Wer ein Token im Protokoll liest, kommt damit bis zu seinem Ablauf in den Raum.

## Was die Anwendung beantwortet

Die Anwendung gibt dem Paket ihre Konten und ihre Rechte:

- `MeetingAccount`: wer handelt (`member`), der Name, den der Raum zeigt (`display_name`), und ob jemand eine
  `MeetingAbility` `may`: Besprechungen überhaupt nutzen (`Use`), Besprechungen planen (`Schedule`), Gastlinks
  herausgeben (`InviteGuests`), moderieren (`Moderate`), beim Planen oder später eine Aufnahme erlauben und sie starten
  (`Record`; als Leitung, bei Anruf und Huddle im Raum) und im Chat der Besprechung schreiben und ihn neben dem Raum
  sehen (`Chat`; so zu beantworten, wie ob jemand den Chat nutzen darf).
- `MeetingUser`: das Konto, das sich anmeldet, `MeetingAccount + Authenticatable<Id = i64>`. Mit dem Feature `ui`
  wollen die Routen einen `MeetingRoutesUser`, der auch ein `ChatUser` des Chats ist: Der Raum zeigt die Unterhaltung
  der Besprechung.
- `MeetingDirectory`: wer überhaupt gerade in Besprechungen darf (`admitted`,
  [oben](#wer-nicht-mehr-in-besprechungen-darf)), wen jemand einladen oder anrufen darf (`reachable`) und wen davon eine
  Suche nach Namen findet (`search`), gegeben mit `MeetingsServiceProvider::directory`. Ohne Verzeichnis kann niemand
  eingeladen, angerufen oder gefunden werden, nur Huddles starten, und alle dürfen in sie hinein.

## Routen

`routes::<User>` antwortet mit JSON, damit eine Anwendung die Routen unter einem Präfix ihrer Wahl einhängt. Mit dem
Feature `ui` antworten `GET /`, `GET /calls`, `GET /recordings`, `GET /{meeting}` und der Gastlink einem Browser mit
einer Seite und einer Anfrage, die JSON will, wie bisher; `GET /{meeting}/room` ist der Raum, für Teilnehmende einer
Besprechung, die nicht beendet ist, und schickt sie zur Seite der Besprechung, sobald sie beendet ist, auch Anfragen von
Inertia. Jede Route für angemeldete Konten fragt zuerst, ob das Konto Besprechungen nutzen (`Use`) und tun darf, was sie
tut, dann, ob es an der genannten Besprechung teilnimmt, und liest erst danach die Eingabe: Alle anderen hören `403`
oder `404`, wie bei einer Besprechung, die es nicht gibt. Eine Eingabe, die nicht passt, antwortet `422` unter ihrem
Feld, mit einer Meldung des Pakets in der Sprache der Anfrage.

Eine Anwendung, die Besprechungen im Betrieb ausschalten kann, hängt die beiden Teile von `routes` einzeln unter
demselben Präfix ein: `attendee_routes::<User>` hinter ihrem Schalter und `media_server_routes` daneben, damit der
Medienserver weiter meldet, wer die Räume verlassen hat, die dann enden.

| Route | Recht neben `Use` | Tut |
|---|---|---|
| `GET /` | | die offenen Besprechungen des Kontos, `?shelf=past` die beendeten oder verpassten, `?shelf=running` die laufenden samt den Huddles seiner Unterhaltungen, 50 je Seite, `?before=` die nächsten |
| `POST /` | `Schedule` | plant eine Besprechung |
| `POST /huddles` | | startet ein Huddle in einer Unterhaltung oder nimmt am dort laufenden teil |
| `POST /calls` | | ruft einen Menschen oder Agenten an |
| `GET /calls` | | die Anrufe des Kontos, 50 je Seite, `?before=` die nächsten; mit dem Feature `ui` die Seite der Anrufe |
| `POST /calls/seen` | | vermerkt die verpassten Anrufe des Kontos als gesehen |
| `GET`, `PUT /settings` | | was das Konto für sich eingestellt hat; `ring_sound`: ob ein Anruf einen Ton spielt |
| `GET /people` | | `?q=` bis zu 20 Menschen und Agenten, deren Namen passen und die das Konto einladen oder anrufen darf, höchstens 120 Suchen in der Minute |
| `GET /recordings` | `ManageRecordings` | die Aufnahmen aller Besprechungen, 50 je Seite, `?before=` die nächsten |
| `GET /transcripts` | | `?q=` die Zeilen jeder Mitschrift, die das Konto lesen darf, mit den Worten, 50 je Seite, `?before=` die nächsten; mit dem Feature `ui` die Seite der Mitschriften |
| `GET /{meeting}` | | die Besprechung mit ihren Teilnehmenden, ihren Einwilligungen und, für Leitende, ihren Gästen; mit dem Feature `ui` nach der Seite die Aufnahmen, die die Person hören darf |
| `GET /{meeting}/room` | | mit dem Feature `ui`: der Raum, und gleich danach der Chat der Besprechung |
| `POST /{meeting}/token` | | die Adresse des Medienservers und ein Token |
| `PUT /{meeting}/answer` | | nimmt einen Anruf an oder lehnt ihn ab |
| `POST /{meeting}/participants` | | lädt ein, als Leitung |
| `POST /{meeting}/messages` | `Chat` | schreibt in den Chat der Besprechung; die erste Nachricht eines Anrufs eröffnet ihn |
| `DELETE /{meeting}/participants/{member}` | | nimmt heraus, als Leitung, oder geht |
| `POST /{meeting}/hang-up` | | legt auf: Ein Anruf zu zweit endet für beide, einer mit mehr Personen läuft weiter; antwortet mit `ended` |
| `POST /{meeting}/end` | | beendet die Besprechung, als Leitung |
| `POST /{meeting}/recording` | `Record` | startet die Aufnahme, als Leitung, bei Anruf und Huddle aus dem Raum; `records`: `sound`, `transcript` oder `sound_and_transcript`; `409` mit der Person, die sie gestartet hat, solange eine läuft |
| `DELETE /{meeting}/recording` | `Use` | beendet die Aufnahme, als Leitung, bei Anruf und Huddle auch mit `Record` |
| `PUT`, `DELETE /{meeting}/recording/permission` | `Record` | erlaubt als Leitung, eine geplante Besprechung aufzunehmen, oder nimmt es zurück, solange nichts aufgenommen wurde |
| `POST /{meeting}/guest-link` | `InviteGuests` | ein Gastlink, als Leitung |
| `GET /{meeting}/guests` | | die Gäste, als Leitung |
| `PUT`, `DELETE /{meeting}/guests/{guest}/admission` | | lässt einen Gast ein oder weist ihn ab, als Leitung |
| `PUT`, `DELETE /{meeting}/consents/{recording\|transcript}` | | willigt für das Konto ein, lehnt ab oder widerruft |
| `DELETE /{meeting}/participants/{member}/consents/{kind}`, `DELETE /{meeting}/guests/{guest}/consents/{kind}` | | widerruft auf Wunsch einer Person deren Einwilligung, als Leitung, als die Person, die den Anruf oder das Huddle aufgenommen hat, oder mit `ManageRecordings` |
| `GET /{meeting}/recordings` | | die Aufnahmen, die das Konto hören darf |
| `GET /{meeting}/recordings/{recording}/audio` | | den Ton der Aufnahme, ab jeder Stelle; `?download=1` für alle, die sie löschen dürfen |
| `DELETE /{meeting}/recordings/{recording}` | | löscht eine beendete Aufnahme, als Leitung, bei Anruf und Huddle als die Person, die sie gestartet hat, oder mit `ManageRecordings` |
| `GET /{meeting}/transcripts` | | die Mitschriften, die das Konto lesen darf, ohne ihre Zeilen |
| `GET /{meeting}/transcripts/{transcript}` | | ihre Zeilen; `?q=` die mit den Worten |
| `GET /{meeting}/transcripts/{transcript}/text` | | den Text zum Herunterladen |
| `DELETE /{meeting}/transcripts/{transcript}` | | löscht eine Mitschrift, deren Aufnahme beendet ist, als Leitung, bei Anruf und Huddle als die Person, die sie gestartet hat, oder mit `ManageRecordings` |

Ohne Anmeldung und ohne CSRF-Token: Die signierte Adresse lässt eine Anfrage herein. Die Sitzungs-Middleware der
Anwendung läuft trotzdem mit, wie auf jeder Seite: Die Lobby setzt das Sitzungs-Cookie, und Sitzungen in der Datenbank
speichern IP-Adresse und User-Agent des Gastes, bis die Sitzung abläuft.

| Route | Öffnet mit | Tut |
|---|---|---|
| `GET /guests/{meeting}` | dem Gastlink | den Titel der Besprechung; mit dem Feature `ui` die Lobby, die nach dem Ende (`409`) oder nach Ablauf des Links (`410`) das sagt |
| `POST /guests/{meeting}` | dem Gastlink | ein Gast kommt an, höchstens 10 je Minute von einer Adresse |
| `GET /guests/{meeting}/{guest}` | der Adresse des Gasts | wo der Gast steht |
| `POST /guests/{meeting}/{guest}/token` | der Adresse des Gasts | ein Token, sobald er eingelassen wurde |
| `PUT /guests/{meeting}/{guest}/consents` | der Adresse des Gasts | willigt ein, lehnt ab oder widerruft |
| `POST /webhooks/media` | der Signatur des Medienservers | hält fest, was der Medienserver meldet |

## MCP-Werkzeuge

Mit dem Feature `mcp` gibt `mcp::tools::<User>(area)` die Routen als Werkzeuge für MCP-Clients auf
laravel-rust-mcp-access, für dieselben Konten: Ein KI-Agent nutzt sie mit seinem eigenen Token, als er selbst. Das
Konto hinter einem Token ist `MeetingHolder::meeting_account`. Ein Agent an einem Eingang der Anwendung
(`McpEntrance`), der ohne Token kommt, nutzt sie als die Person, die der Eingang nennt, mit deren Rechten.
Drei Werkzeuge bleiben der Person selbst: `meeting_consent_give`, denn die Einwilligung in eine Aufnahme ist ihre
Erklärung (DSGVO Art. 7), `meeting_join_token`, das den Agenten unter ihrem Namen in den Raum ließe, und
`meeting_guest_admit`, denn er könnte sich selbst als Gast einlassen. Ein Agent liest „Das kann nur die Person selbst,
kein Agent.“ (`ONLY_THE_PERSON`); eine Einwilligung ablehnen oder widerrufen und einen Gast abweisen darf er.

| Werkzeug | Recht neben `Use` | Tut |
|---|---|---|
| `meetings_list` | | listet die offenen, vergangenen oder laufenden Besprechungen des Inhabers |
| `meeting_get` | | zeigt eine Besprechung |
| `meeting_create` | `Schedule`, außer für ein Huddle | plant eine Besprechung, mit `conversation` ein Huddle |
| `meeting_call` | | ruft einen Menschen oder Agenten an |
| `meeting_calls_list` | | listet die Anrufe des Inhabers und welche er verpasst und nicht gesehen hat |
| `meeting_calls_seen` | | vermerkt die verpassten als gesehen |
| `meeting_settings_get`, `meeting_settings_update` | | zeigt oder ändert, was der Inhaber für sich eingestellt hat, etwa seinen Klingelton |
| `meeting_people` | | findet bis zu 20 Menschen und Agenten nach Namen, die der Inhaber einladen oder anrufen darf, mit ihren Schlüsseln |
| `meeting_answer` | | nimmt einen Anruf an oder lehnt ihn ab |
| `meeting_invite` | | lädt ein, als Leitung |
| `meeting_message` | `Chat` | schreibt in den Chat der Besprechung; die erste Nachricht eines Anrufs eröffnet ihn |
| `meeting_remove` | | nimmt heraus, als Leitung, oder geht |
| `meeting_join_token` | | die Adresse des Medienservers und ein Token |
| `meeting_hang_up` | | legt einen Anruf auf; einer zu zweit endet damit für beide |
| `meeting_end` | | beendet eine Besprechung, als Leitung |
| `meeting_recording_allow` | `Record` | erlaubt als Leitung, eine geplante Besprechung aufzunehmen, oder nimmt es mit `allowed: false` zurück, solange nichts aufgenommen wurde |
| `meeting_recording_start` | `Record` | startet die Aufnahme, als Leitung, bei Anruf und Huddle aus dem Raum |
| `meeting_recording_stop` | `Use` | beendet die Aufnahme, als Leitung, bei Anruf und Huddle auch mit `Record` |
| `meeting_guest_link` | `InviteGuests` | ein Gastlink, als Leitung |
| `meeting_guests_list` | | die Gäste, als Leitung |
| `meeting_guest_admit`, `meeting_guest_turn_away` | | lässt einen Gast ein oder weist ihn ab, als Leitung |
| `meeting_consent_give`, `meeting_consent_withdraw` | | willigt für den Inhaber ein, lehnt ab oder widerruft; mit `attendee` widerruft es auf Wunsch einer Person deren Einwilligung, als Leitung, als die Person, die den Anruf oder das Huddle aufgenommen hat, oder mit `ManageRecordings` |
| `meeting_recordings_list` | | die Aufnahmen, die der Inhaber hören darf; ohne `meeting` die aller Besprechungen, mit `ManageRecordings` |
| `meeting_recording_delete` | | löscht eine Aufnahme, als Leitung, bei Anruf und Huddle als die Person, die sie gestartet hat, oder mit `ManageRecordings` |
| `meeting_transcripts_list` | | jede Mitschrift, die der Inhaber lesen darf, 50 auf einmal, die neuesten zuerst: welche Art, wann und wer spricht |
| `meeting_transcripts_search` | | die Zeilen jeder Mitschrift, die der Inhaber lesen darf, mit den Worten, jede mit Art und Zeit des Gesprächs |
| `meeting_transcript_read` | | eine Mitschrift einer Besprechung, ohne `transcript` die neueste, ihre Zeilen oder mit `query` die mit den Worten, bis zu 500 ab `from_line` |
| `meeting_transcript_delete` | | löscht eine Mitschrift, als Leitung, bei Anruf und Huddle als die Person, die sie gestartet hat, oder mit `ManageRecordings` |

Ein Werkzeug, das etwas ändert, sperrt zuerst die genannte Besprechung, fragt dann nach den Rechten, dann, ob der
Inhaber teilnimmt und, wo es um Leitende geht, leitet, und liest erst danach seine Argumente. Ein Token, das nur liest,
bekommt `meetings_list`, `meeting_get`, `meeting_calls_list`, `meeting_settings_get`, `meeting_people`,
`meeting_guests_list`, `meeting_recordings_list`, `meeting_transcripts_list`, `meeting_transcripts_search` und
`meeting_transcript_read`. Ein Feld, das ein Werkzeug nicht kennt, lehnt es mit dessen Namen ab. Die Beschreibungen und
der Grund, mit dem ein Werkzeug den Inhaber abweist (`403`) oder den der Stand der Besprechung gerade nicht zulässt
(`409`), kommen in der Sprache, die `McpHolder::speaking` setzt.

## Echtzeit

`channels::<User>` erlaubt den privaten Kanal `meetings.members.person.{id}` nur dieser Person, solange sie
Besprechungen nutzen darf. Jede Änderung meldet sich der Anwendung als Event, sobald ihre Transaktion festgeschrieben
ist, gesendet auf den Kanälen der Mitglieder, die sie betrifft: `MeetingCreated`, `Invited`, `ParticipantRemoved`,
`CallAnswered`, `ChatOpened`, `MeetingEnded`, `GuestWaiting`, `GuestAnswered` (an die Leitenden), `ConsentChanged` (eine
Ablehnung nur an die Person selbst), `RecordingAllowed`, `RecordingStarted`, `RecordingEnded`, `RecordingUnavailable`
und `RecordingResumed` (an die Leitenden und die Person, die sie gestartet hat), `TranscriptReady` (an die Leitenden
einer geplanten Besprechung und alle, die im Raum waren und noch teilnehmen) und
`MissedCallsSeen` (an die Person, die sie gesehen hat). `MeetingCreated` nennt, wie die Anwendung die Person zeigt, die
sie angelegt hat (`by_profile`), damit eine Seite ohne Nachfrage zeigt, wer anruft. `AttendeeJoined` und `AttendeeLeft`,
aus den Meldungen des Medienservers, `TrackRecordingStarted`, `TrackRecordingEnded`, `TrackLost`, `RecordingAccessed`
und `RecordingDeleted` sowie `HostReplaced`, nachdem eine Leitung gelöscht wurde oder nicht mehr darf, und
`MeetingDeleted` sind für eigene Listener der Anwendung und werden nicht gesendet.

## Seiten

Mit dem Feature `ui` schreibt `laravel meetings:ui` die Seiten und Komponenten in `resources/js` der Anwendung, wie
`laravel chat:ui` die des Chats, und `assert_ui_current` lässt einen Test der Anwendung scheitern, bis der Befehl nach
einem Update wieder lief. Sie nutzen die shadcn/ui-Komponenten der Anwendung und für den Raum livekit-client in genau
`LIVEKIT_CLIENT` (2.26.3): Der Befehl schreibt nichts, solange `package.json` es nicht nennt (`npm install --save-exact
livekit-client@2.26.3`), und ebenso sonner, den Toaster von shadcn/ui, dessen `<Toaster />` das Layout der Anwendung
zeigt (`npx shadcn@latest add sonner`). Nur der Chunk des Raums trägt den Client; die Lobby eines Gastes lädt ihn,
sobald die Leitung ihn hereingelassen hat.

| Seite | Zeigt |
|---|---|
| `vendor/meetings/Index` | die Besprechungen der Person in einem Fach: offen, läuft gerade, vergangen; das Planen und Anrufen |
| `vendor/meetings/Calls` | die Anrufe der Person, mit einem Knopf zum Zurückrufen, und den Schalter ihres Klingeltons; das Öffnen vermerkt die verpassten als gesehen |
| `vendor/meetings/Show` | Kamera und Mikrofon vor dem Raum, die Teilnehmenden mit den Knöpfen der Leitung und am eigenen Namen das Verlassen nach Bestätigung, Gäste; für die Leitung den Schalter, ob die Besprechung aufgenommen werden darf; ob die Person aufgenommen und mitgeschrieben werden darf, was sie hier auch nach der Besprechung widerruft; die Aufnahmen, die sie hören darf, mit Player, und für alle, die es dürfen, Herunterladen, Löschen und das Löschen der Spuren einer Person auf Wunsch; die Mitschriften, die sie lesen darf, mit einer Suche in jeder und dem Text zum Herunterladen, und für alle, die es dürfen, das Löschen |
| `vendor/meetings/Transcripts` | die Mitschriften aller Besprechungen, die die Person lesen darf, und eine Suche durch alle |
| `vendor/meetings/Recordings` | die Aufnahmen aller Besprechungen, für alle, die `ManageRecordings` dürfen |
| `vendor/meetings/Room` | Kamera und Bildschirm aller mit Ton, die eigenen Knöpfe, daneben den Chat und die Personen; während einer Aufnahme, dass sie läuft oder gestört ist, wer aufgenommen wird und wessen Worte mitgeschrieben werden, und die Frage, ob die Person dem zustimmt, was behalten wird; für alle, die aufnehmen dürfen, die Wahl, was behalten wird, oder wer die laufende Aufnahme gestartet hat; für die Leitung das Erlauben, wo es fehlt |
| `vendor/meetings/Guest` | Name und Einwilligung eines Gastes und, davon getrennt, ob er aufgenommen und mitgeschrieben werden darf, das Warten, bis die Leitung ihn hereinlässt, dann den Raum |

`vendor/meetings/Show` bietet das Verlassen nur in einer geplanten Besprechung an, die nicht beendet ist; bei einem
Anruf und einem Huddle gibt es den Knopf nicht. Wer sie leitet und allein darin ist, wird gefragt, ob sie endet oder
offen bleibt: Offen läuft sie ohne jemanden bis zu ihrem geplanten Ende, und niemand kann die Person wieder einladen.
Ein Gast im Raum zählt mit, ein wartender nicht.

Solange ein Anruf klingelt, sagt der Raum des Anrufers, bei wem, mit einem leisen Freizeichen (425 Hz, eine Sekunde von
fünf, erst nach einer Aktion auf der Seite, wie Browser es verlangen) und einem Knopf, der für beide auflegt; auch das
Verlassen des Raums legt auf, und „Für alle beenden“ wartet, bis jemand hereinkommt. Ein abgelehnter oder verpasster
Anruf sagt es mit Namen in einem Hinweis, und die Seite des Anrufs bietet dem Anrufer an, noch einmal anzurufen; wer
selbst aufgelegt hat, liest dort, dass es so war, im selben Tab.

Im Raum kommen die Kameras seitenweise, neun am Rechner und vier am Handy; ein geteilter Bildschirm, in der
Sprecheransicht wer gerade spricht, steht groß mit vier Kameras daneben. Eine Kachel, die nicht zu sehen ist, hat kein
Element für ihr Video, also abonniert der Client kein Video, das er nicht zeigt. Gehobene Hände und Reaktionen gehen
über den Datenkanal des Raums von Browser zu Browser, die Anwendung speichert keine davon; wer später kommt, erfährt
von einer gehobenen Hand von ihrem Besitzer. Mikrofon, Kamera und, wo der Browser es erlaubt, Lautsprecher wechselt
man, ohne den Raum zu verlassen; hält der Browser den Ton bis zu einem Klick zurück wie Safari, bietet der Raum einen
Knopf dafür an; und der Bildschirm eines Handys bleibt an, solange der Raum offen ist.

Was die Anwendung in ihren eigenen Rahmen setzt, kommt aus `resources/js/vendor/meetings/`:

- `IncomingCall` (`ringing.tsx`): die Anrufe, die klingeln, über jeder Seite: ein Fenster in der Mitte, das zeigt, wer
  anruft, und ein Toast mit denselben Knöpfen, der bleibt, wenn Escape das Fenster schließt. Annehmen öffnet den Raum.
  Es klingelt mit Ton in einem der Tabs der Person, nach einer Aktion auf der Seite und solange sie ihn nicht
  abgeschaltet hat, und vibriert, wo das Gerät es kann.
- `RingtoneSetting` (`settings.tsx`): der Schalter dieses Tons, für die Einstellungen der Anwendung.
- `TranscriptReadyToast` (`ready.tsx`): sagt, dass die Mitschrift einer Besprechung fertig ist, in der die Person war,
  mit einem Knopf, der die Besprechung öffnet.
- `RunningMeetings` (`running.tsx`): ein Banner, solange Besprechungen der Person laufen, aus
  `meetings_of(member, Shelf::Running, None)`, das die Anwendung ihren Seiten mitgibt; ihre Zahl neben dem
  Menüeintrag zeigt die Anwendung selbst, damit der Rahmen jeder Seite die Texte der Besprechungen nicht lädt.
- `HuddleButton` (`huddle.tsx`): für den Kopf einer Unterhaltung, über die `ChatSlots` des Chats.
- `MeetingSlots` (`slots.tsx`): Die Anwendung reicht dem Raum das `ConversationPanel` des Chats, damit die
  Besprechungen keinen eigenen Chat mitbringen.

Die Texte gibt es auf Deutsch und Englisch, und eine Anwendung überschreibt jeden unter demselben Schlüssel in den
Übersetzungen, die sie ihren Seiten mitgibt. Mitglieder werden geduzt und Gäste gesiezt: Von einem Text, den beide
sehen, etwa der Frage nach einer Einwilligung, überschreibt eine Anwendung den Wortlaut für Gäste unter dem Schlüssel
mit `_guest`, etwa `meetings.recording.question_guest`.

Was der Server sagt, die Prüfung eines Felds, eine Absage und die Beschreibungen der Werkzeuge, kommt in der Sprache der
Anfrage, `APP_LOCALE` oder `lang::set_locale` des Frameworks. Deutsch bringt das Paket mit, `lang/de.json`, unter dem
englischen Text; für eine weitere Sprache oder eigenen Wortlaut kommt der englische Text in die eigene
`lang/<locale>.json`, die vor der des Pakets gilt.

## Was der Browser erlauben muss

Der Raum schickt Kamera, Mikrofon und einen geteilten Bildschirm an den Medienserver und lässt den Bildschirm eines
Handys an. Eine Anwendung, die Sicherheits-Header sendet, erlaubt das den Seiten des Raums:

- `Content-Security-Policy`: `connect-src` nennt den Medienserver, `wss://` und `https://` (livekit-client fragt
  beide), neben dem eigenen Ursprung der Anwendung.
- `Permissions-Policy`: `camera`, `microphone`, `display-capture` und `screen-wake-lock`, jeweils für `(self)`. Eine
  strenge Richtlinie ohne `screen-wake-lock` zeigt keinen Fehler: Der Browser verweigert die Sperre, und in einer
  langen Besprechung wird der Bildschirm des Handys dunkel.

## Regeln, die jede Änderung einhält

- Jede Änderung ist eine Funktion, die eine Route, ein MCP-Werkzeug und der eigene Code der Anwendung gleichermaßen
  aufrufen. Sie läuft in einer Transaktion, die zuerst die Zeile der Besprechung sperrt, dann liest, prüft und
  schreibt: Eine Leitung, die einen Gast einlässt, und eine andere, die ihn abweist, ein Beitritt und das Ende, eine
  Antwort auf einen Anruf und der Job, der ihn als verpasst markiert, kommen nacheinander dran, und eine Ablehnung
  kommt, bevor etwas geschrieben ist. Auf SQLite, das keine Zeilensperren kennt, nimmt ein Schreiben, das nichts
  ändert, zuerst die Sperre der Datenbank. Die ignorierten Tests in `tests/meetings/concurrency.rs` lassen solche
  Änderungen gleichzeitig auf PostgreSQL, MySQL, MariaDB und SQLite laufen.
- In einer Unterhaltung können nicht zwei Huddles laufen: Die Spalte `running_key` ist eindeutig, und der zweite Start
  nimmt am ersten teil.
- Wer nicht teilnimmt, bekommt `404`, so bleibt verborgen, dass es die Besprechung gibt. Wer teilnimmt, aber etwas nicht
  darf, bekommt `Refused` (`403`), und eine Änderung, die zu spät kommt, `NotNow` (`409`), jeweils mit einer Meldung
  des Pakets.
- Das Lesen braucht dieselben Abfragen, wie viele Besprechungen und Teilnehmende es auch gibt: die Liste eine, eine
  Besprechung vier, eine fünfte für die Gäste, wenn eine Leitung fragt, eine weitere für die Aufnahme, wenn die
  Besprechung eine erlaubt, und noch eine dafür, was die Aufnahmen den Lesenden gefragt haben, wenn aufgenommen
  wurde. Ihre Aufnahmen brauchen drei mehr, mit ihren Spuren und wessen sie sind, und die Liste
  aller Aufnahmen vier, mit den Titeln der Besprechungen. Ihre Mitschriften brauchen drei, mit ihren Sprechenden und
  dem, was noch wartet.

## Grenzen

- Eine Datenbank je Anwendung: Die Tabellen haben keine Spalte für einen Mandanten.
- Die Webhooks des Medienservers kommen über eine Adresse und einen Schlüssel für die ganze Anwendung.
- Nur der Ton wird aufgenommen, und nur auf lokale Disks. Eine Datei wird nur für die Mischung und für ihre Mitschrift
  entschlüsselt, die Mischung in einem eigenen Ordner, der danach gelöscht wird.
- Eine Mitschrift ist nur Text: keine Zusammenfassung und keine Nachricht an die Anwesenden, wenn sie fertig ist.
- Das Stummschalten anderer im Raum kommt in einer späteren Version; Gäste sehen den Chat der Besprechung nicht.
- Wer herausgenommen oder abgewiesen wurde und sich in der Minute, die sein Token gilt, wieder verbindet, ist im Raum,
  bis die Meldung des Medienservers ankommt und das Paket ihn wieder herausnimmt, einen Augenblick später.

## Entwickeln

- `cargo test --all-features --locked` gegen die Datenbank, die `DATABASE_URL` nennt: PostgreSQL, MySQL, MariaDB oder
  SQLite (`-- --test-threads=1`), jeder Test auf einer eigenen Kopie.
- Ohne Features, wie eine Anwendung ohne Inertia das Crate bekommt, der Job Core alone der CI:
  `cargo clippy --all-targets --locked -- -D warnings` und `cargo test --locked`. Mit jeder Kombination der Features,
  der Job Features der CI: `scripts/check-features.sh` prüft die Bibliothek und ihre Tests mit clippy in jeder.
  `scripts/rust-like-ci.sh` führt die Jobs Rust, Core alone, Features und die Datenbank-Jobs der CI in Docker mit der
  dort festgelegten Rust-Version aus.
- Die Tests gleichzeitiger Änderungen leeren ihre Datenbank: Die Suite lässt sie aus, und sie laufen nur, wenn
  `MEETINGS_CONCURRENCY` dieselbe Datenbank nennt wie `DATABASE_URL`. `scripts/concurrency.sh` lässt sie auf eigenen
  Datenbanken laufen; CI lässt sie ebenfalls laufen. Auf MySQL und MariaDB findet eine Volltextsuche nur Zeilen, die
  committet sind, was ein Test der Suite nie ist: Dort wird die Suche in Mitschriften unter ihnen getestet.
- `npm ci`, danach `npm test`, `npm run types:check` und `npm run check` für die Seiten. `MEETINGS_BLESS=1 cargo test
  --all-features pages::` schreibt die Typen der Seiten in `resources/js/wayfinder` neu.
- `tests/meetings/live.rs` läuft gegen einen echten LiveKit-Server und seinen Client `lk`, wie seine Dokumentation
  sagt; Suite und CI lassen ihn aus.

## Lizenz

MIT, siehe [LICENSE](LICENSE).
