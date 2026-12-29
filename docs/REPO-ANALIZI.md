# Referans repo analizi

İnceleme tarihi: 23 Aralık 2026. İncelenen commit'ler tabloda.

| Repo | Commit | Lisans | Güçlü yanı | Bizdeki karşılığı |
|---|---|---|---|---|
| [bachxuantrann/pc-manager](https://github.com/bachxuantrann/pc-manager) | `499df12` | MIT veya Apache-2.0 | Kural tabanlı temizlik, sabit yasaklı yol listesi, yönetici yetkisi olmadan çalışma | Temizlik kurallarının biçimi ve bir bölümü uyarlandı (`rules/cleaner.toml`), güvenlik modeli yeniden yazıldı (`safety.rs`) |
| [mrelph/WinMole](https://github.com/mrelph/WinMole) | `3449eec` | MIT | Önce/sonra durumunu kaydeden işlem günlüğü, geri alınabilir ayarlar, geliştirici temizliği | `journal.rs`, `privacy.rs`, `dev.rs` aynı fikri kendi kodumuzla uygular |
| [qarmin/czkawka](https://github.com/qarmin/czkawka) | `65cfd4f` | Çekirdek MIT, Krokiet arayüzü GPL-3.0 | Boyut → kısa hash → tam hash ile yinelenen dosya bulma, hard link ayıklama | `dupes.rs` aynı aşamaları izler; kod kopyalanmadı, GPL bölümüne bakılmadı |
| [ChrisTitusTech/winutil](https://github.com/ChrisTitusTech/winutil) | `main`, 29 Aralık 2026 | MIT | Windows tercihleri, winget ile toplu kurulum, klasik pencerelere kısayol | `PREFERENCES` (`privacy.rs`), `catalog.rs`. Ayar ve program seçimi uyarlandı, betikler alınmadı |
| [HuhDept/WinRust](https://github.com/HuhDept/WinRust) | `6e892a1` | MIT veya Apache-2.0 | Değiştirmeden önce eski değeri saklama, küçük Win32 araçları | Yalnızca fikir. Kod alınmadı |

## Bilerek almadıklarımız

- **pc-manager:** toplu "Boost" (standby listesi boşaltma). Boş RAM sayısını büyütür, bilgisayarı hızlandırmaz.
- **WinMole:** registry temizliği, `vendor`/`bin`/`dist` adlı her klasörü silme. Biz klasörün yanında proje dosyası arıyoruz.
- **WinRust:** Windows Search, görev çubuğu veya Explorer'ı değiştirme ve kapatma. (Windows'un kendi görev çubuğu ve Explorer seçeneklerini açıp kapatmak bunun dışında: eski değer saklanır.)
- **WinUtil:** BitLocker, bildirimler, IPv6 ve arama dizinini kapatma, Edge ve OneDrive'ı zorla silme, svchost ayarı, servisleri topluca elle başlatmaya alma, imzasız RDP uyarısını kapatma, dışarıdan betik veya program indirip çalıştırma.
- **WinRust notu:** Proje, işlerinin Anthropic tarafından model eğitiminde kullanılmasına itiraz eden bir bildirim yayımlıyor. Lisansı yeniden kullanıma izin verse de bu projeye oradan kod alınmadı.
