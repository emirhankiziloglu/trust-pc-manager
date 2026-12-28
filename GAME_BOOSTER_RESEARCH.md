# Oyun Güçlendirici: araştırma

İnceleme: 27 Aralık 2026. Projeler yalnızca kaynak kodu okunarak incelendi; hiçbiri derlenmedi ya da çalıştırılmadı.
Aşağıdaki "hız artışı" değerlendirmeleri de bu yüzden ölçüm değil, kodda kanıt olup olmadığıdır.

## Sonuç

- İncelenen kodların hiçbirinde, iddia edilen FPS artışını kanıtlayan bir ölçüm görmedik. Biz de yüzde vermiyoruz; yerine kullanıcının kendi bilgisayarında ölçen bir karşılaştırma var.
- **Hiçbir projeden kod kopyalanmadı.** Lisansı uygun olanlardan da yalnızca fikir ve yöntem alındı.
- En sık görülen kusur geri almadadır: eski değer değil "varsayılan" yazılıyor, kayıt değişiklikten sonra tutuluyor veya kullanıcının sonraki seçimi eziliyor.

## Projeler ve lisansları

| Proje | Commit | Lisans | İşe yarayan fikir | Almadığımız ya da kusurlu bulduğumuz |
|---|---|---|---|---|
| [leanfps](https://github.com/Jamailar/leanfps) | `470562b` | MIT | Süreç içinde ETW, L3 boyutuna göre çekirdek topolojisi, kurtarma defteri | Standby listesi boşaltma |
| [Bolid](https://github.com/Racosti/Bolid) | `5845a32` | MIT | Takılma tanımı (medyanın iki katı ve en az 8 ms), o andaki sayaçlarla eşleme | |
| [framesage-win](https://github.com/franzjeger/framesage-win) | `12143ea` | Apache-2.0 veya MIT | Güvenli liste, taban ölçümü, gürültüden büyük olmayan farkı saymama | |
| [PureFrame](https://github.com/Nightwolves597/PureFrame) | `a15f3ad` | MIT | Süreci oluşturulma zamanıyla doğrulama | |
| [Game-Accelerator](https://github.com/zhang-forever/Game-Accelerator) | `4c72849` | MIT | Yalnızca değer hâlâ bizimse geri alma, kilit dosyası | |
| [vram-guard](https://github.com/Volo-Mori/vram-guard) | `6dcd1ee` | MIT | PDH ile süreç başına VRAM | Programları zorla kapatma |
| [quick-fps-optimizer](https://github.com/SeguraM03/quick-fps-optimizer) | `adc96d1` | MIT | Önce kayıt sonra değişiklik, bilinmeyene dokunmama | |
| [nem0w-gameboost](https://github.com/nem0w/nem0w-gameboost) | `2e21e48` | MIT | | |
| [voltopt](https://github.com/YounesBDz/voltopt) | `18073c3` | MIT | | BCD ve zamanlayıcı ayarı, EPP'yi sabit 33 değerine "geri alma", oyun olmayan "kıyaslama" |
| [OpenGameBoost](https://github.com/bensheed/OpenGameBoost) | `5967b78` | MIT | | Çalışma kümesi boşaltma, sabit varsayılana dönme |
| [zenith-win](https://github.com/NEGG0/zenith-win) | `15dc0b5` | MIT | | Çalışma kümesi / standby boşaltma |
| [SysTuneX](https://github.com/Anton-Babaskin/SysTuneX) | `eb809fe` | MIT | | Bellek boşaltma, zamanlayıcı ayarı. DXGI olay süzgeci büyük olasılıkla hiçbir olayla eşleşmiyor (çalıştırıp denemedik) |
| [PresentMon](https://github.com/GameTechDev/PresentMon) | `02aa098` | MIT | Present olaylarının anlamı, CSV sütunları | Paketlenmedi, aşağıya bak |
| [CapFrameX](https://github.com/CXWorld/CapFrameX) | `46f7632` | MIT; bazı ikili dosyalar MPL-2.0 | "%1 low ortalaması" ölçüsünün tanımı, CSV sütunları | |
| [Feral gamemode](https://github.com/FeralInteractive/gamemode) | `a74b810` | BSD-3-Clause | Birden çok oyunda sayaç, yalnızca değişmemişse geri alma | Linux'a özgü |
| [AutoActions](https://github.com/Codectory/AutoActions) | `554b280` | **GPL-3.0** | Oyun başına ekran profili fikri | Eski durumu saklamıyor, ekran modunu kalıcı yazıyor. Kod alınmadı |
| [warden](https://github.com/wardenpc/warden) | `68656fd` | **GPL-3.0** | Ekran modunu önce sınama; hile korumasına dokunmama testi | Kod alınmadı |
| [ToX-Free-Utility](https://github.com/ToXTweaks/ToX-Free-Utility) | `aac9f61` | **AGPL-3.0**, README ayrıca "Proprietary" diyor | | Toplu kayıt defteri paketleri, güvenlik azaltımlarını kapatma. Kod alınmadı |
| [GameFocus](https://github.com/kabrik-gg/GameFocus) | `21bf184` | **Lisans yok** | Ses çalan programı koruma | Kaydı, programı durdurduktan sonra yazıyor. Kod alınmadı |
| [GameBooster](https://github.com/zehelh/GameBooster) | `d6e01f1` | **Lisans yok** | | Defender/VBS değişiklikleri, bellek boşaltma. Kod alınmadı |
| [SanGraphic/gamemode](https://github.com/SanGraphic/gamemode) | `c84c0ad` | **Lisans dosyası yok**, yalnızca README rozeti | | Güvenlik ayarları, sabit varsayılana dönme. Kod alınmadı |

## Teknik kararlar

**FPS ölçümü.** Oyuna kütüphane sokmak yerine Windows'un yazdığı ETW olaylarını kendi kodumuzla okuyoruz. PresentMon'u paketlemek
yasal olarak mümkündü (MIT, lisans metniyle), ama yaklaşık 1 MB'lık ayrı bir program demekti ve aynı izni o da istiyor. Bedeli:
yalnızca *üretilen* kareyi ölçüyoruz. *Ekrana ulaşan* kare bilgisi ancak PresentMon/CapFrameX CSV'si içe aktarılınca gösteriliyor.

**İzin.** Windows bu olayları yöneticilere ve "Performans Günlüğü Kullanıcıları" grubuna verir. Sürekli çalışan bir yönetici hizmeti
kurmak yerine iki yol sunuluyor: hesabı bir kez gruba eklemek veya yalnızca o oyun boyunca çalışan yetkili yardımcı.

**Arka plan.** Oyunun önceliğini yükseltmiyor, rakip yükü azaltıyoruz: öncelik, EcoQoS, bellek ve disk önceliği. Hepsi süreç
başına ve geri okunabilir. Çekirdek ayırma yalnızca işlemcide iki tür çekirdek (büyük L3 veya P/E) varsa sunulur ve
varsayılan olarak kapalıdır.

**Sıcaklık.** Ekran kartı değerleri NVIDIA sürücüsünün kendi kütüphanesinden (NVML) ve Windows'tan okunur. İşlemci sıcaklığı çekirdek
sürücüsü ister; bu sürücüler güvenlik açığı geçmişi olan ve hile korumalarının engellediği bir türdür, bu yüzden kullanılmadı.

## Bilerek reddedilenler

RAM temizleme ve çalışma kümesi boşaltma, Defender / güvenlik duvarı / Windows Update kapatma, Explorer'ı sonlandırma, HPET ve BCD,
gerçek zamanlı öncelik, kayıt defteri paketleri, hız aşırtma ve düşük voltaj, gölgelendirici önbelleğini toptan silme, DLL enjeksiyonu,
oyun belleğine erişim, hile korumasına dokunma, TCP/Nagle ayarları, uydurma yüzde.
