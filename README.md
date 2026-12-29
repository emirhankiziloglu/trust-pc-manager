<img src="src/logo.svg" alt="" width="88">

# TRust PC Manager

Windows 11 için açık kaynaklı bakım ve temizlik uygulaması. Reklam, abonelik ve telemetri yok.
*[English below](#english)*

![Kolay mod](docs/easy-mode.png)

## Kurulum

[Son sürümü indir](https://github.com/emirhankiziloglu/trust-pc-manager/releases/latest) ve `setup.exe` dosyasını çalıştır. Kurulum Program Files'a yapıldığı için yönetici onayı ister. Dosyada ücretli bir kod imzalama sertifikası olmadığından Windows SmartScreen "bilinmeyen yayımcı" uyarısı gösterebilir. Sonraki sürümler uygulamanın içinden, imzası denetlenerek kurulur.

## Neler yapar

- **Tek tıkla tarama:** gereksiz dosyalar, gizlilik ayarları, bozuk başlangıç kayıtları, program güncellemeleri, disk ve güvenlik durumu. Puan, listelenen bulguların toplamıdır.
- **Temizlik:** 40 civarında, tek tek seçilebilen önbellek kuralı. Silmeden önce boyut ve dosyalar gösterilir.
- **Disk alanı, yinelenen dosyalar, geliştirici önbellekleri** ve proje çıktıları (`node_modules`, `target`, `.venv`).
- **Başlangıç programları, servisler, canlı izleme** (işlemci, bellek, ekran kartı, disk) ve işlemler.
- **Windows ayarları:** dosya uzantıları, sola yaslı görev çubuğu, “Görevi sonlandır”, koyu tema, fare hızlandırması ve benzerleri tek yerde; klasik Denetim Masası pencereleri de burada. Her değişiklik geri alınır.
- **Program kurma:** yaygın programlardan oluşan sabit bir listeden seçtiklerini winget ile birlikte kurar.
- **Program kaldırma** ve ardından kalıntı temizliği. **winget** ile güncelleme.
- **Gizlilik ayarları:** her birinin eski değeri saklanır.
- **Oyun güçlendirici:** Steam, Epic, GOG, EA, Ubisoft, Battle.net, Riot ve Xbox oyunlarını tanır, arka planı kısar, oyun başına ekran ve ses ayarı uygular, bitince geri alır. FPS'i oyuna girmeden ölçer ve güçlendirmenin işe yarayıp yaramadığını karşılaştırmayla gösterir. FPS sayımı bir kez Windows izni ister. [Sınırları](GAME_BOOSTER_PLAN.md#bilinen-sınırlar)
- **Çalışma ve Pil profilleri.**
- **Ekran görüntüsü:** kısayolla alan ya da pencere seç, üzerine çiz, gizli yeri mozaikle, kopyala veya kaydet. İkinci bir kısayol videodaki, resimdeki ya da programdaki yazıyı panoya alır. Kısayolları sen seçersin, hiçbir şey internete yüklenmez.
- **Renk seçici:** kısayolla ekrandaki herhangi bir rengi al. Fare tekerleği büyüteci açar; düzenleyicide geçmiş, açık ve koyu tonlar ve 16 hazır biçim (HEX, RGB, HSL, CMYK, Oklch…) var, kendi biçimini de ekleyebilirsin. Çalışma biçimi PowerToys Renk Seçici ile aynıdır.
- **Şifre yazıcı:** kısayola basınca şifreni (istersen kullanıcı adıyla) o an açık olan alana yazar. Windows hesabınla şifrelenir, bilgisayardan çıkmaz.
- **Windows onarımı:** DISM, SFC, CHKDSK, geri yükleme noktası.
- **Otomatik bakım**, işlem geçmişi ve geri alma.
- **Kolay mod** ve **Uzman mod**, açık ve koyu tema, Türkçe ve İngilizce, imzalı uygulama içi güncelleme.

## Bilerek yapmadıkları

Kayıt defteri "temizliği", bellek "boşaltma", Defender, güvenlik duvarı veya Windows Update'i kapatma, uydurma hız vaatleri.

## Yönetici hakkı

Uygulama normal kullanıcı olarak çalışır. Yalnızca servis değişikliği veya sistem onarımı gibi adımlarda Windows onayı ister. Onaylanan yardımcı işlem serbest komut değil, sabit bir işlem listesini kabul eder.

## Geri alma

| İşlem | Geri alınır mı |
| --- | --- |
| Başlangıç, servis, gizlilik, Windows ayarı ve profil değişiklikleri | Evet, önceki değere |
| Yinelenen ve büyük dosyalar, kaldırma kalıntıları | Evet, Geri Dönüşüm Kutusu'ndan |
| Önbellek ve geçici dosyalar | Hayır. Ayarlardan "Geri Dönüşüm Kutusu'na taşı" açılırsa evet |
| Program kurma, kaldırma, güncelleme, Windows onarımı | Hayır |

## Derleme

Rust (stable), Node 24 ve Visual Studio C++ araçları gerekir.

```powershell
npm ci
npm run tauri dev
npm test
cargo test -p trust-core
npm run tauri build
```

Güncelleme dosyaları imzalandığı için `tauri build`, `TAURI_SIGNING_PRIVATE_KEY` değişkenini ister. Kendi anahtarınla derlemek için `npx tauri signer generate` çıktısındaki açık anahtarı `src-tauri/tauri.conf.json` içine yaz.

Yeni sürüm: `package.json`, `Cargo.toml` içindeki sürümü artır ve `v0.2.0` gibi bir etiket gönder. Gerisini [release.yml](.github/workflows/release.yml) yapar.

Mimari: [docs/MIMARI.md](docs/MIMARI.md). İncelenen projeler: [docs/REPO-ANALIZI.md](docs/REPO-ANALIZI.md).

## English

Open source maintenance app for Windows 11, without ads, subscriptions or telemetry.

![Expert mode](docs/expert-mode.png)

One-click scan, cache cleaning with preview, disk space and duplicate analysis, developer caches, startup and service control, live monitoring, uninstaller with leftover cleaning, winget updates and one-click installs from a fixed list of popular programs, reversible privacy settings and Windows preferences (file extensions, taskbar, dark theme, mouse acceleration and more), a game booster (finds your games, turns busy background programs down, per-game screen and sound settings, FPS measured without touching the game, before/after comparison, everything undone when the game ends), work/battery profiles, a screenshot tool with drawing and on-screen text copying (offline, with your own shortcuts), a colour picker (magnifier, history, shades, 16 formats plus your own, works like the one in PowerToys), a password typer (a shortcut types your password into the current field), Windows repair tools, scheduled cleaning, history with undo, and signed in-app updates. Easy and Expert mode, light and dark theme, Turkish and English.

It does not "clean" the registry, "flush" memory, or switch off Defender, the firewall or Windows Update. It runs as a normal user and asks for approval only for steps that need it; the elevated helper accepts a fixed list of operations, never free commands.

Install: [download the latest release](https://github.com/emirhankiziloglu/trust-pc-manager/releases/latest) and run `setup.exe`. It has no paid code-signing certificate, so SmartScreen may warn about an unknown publisher.

Build: see the commands above. To release, raise the version in `package.json` and `Cargo.toml` and push a tag such as `v0.2.0`.

## Yapımcı / Made by

[Emirhan Kızıloğlu](https://github.com/emirhankiziloglu)

## Lisans / Licence

[MIT](LICENSE). Third-party parts: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
