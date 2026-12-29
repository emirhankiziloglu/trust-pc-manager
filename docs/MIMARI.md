# Mimari ve geliştirme planı

```
React + MUI (src/)  ──invoke/emit──►  src-tauri (kabuk, tepsi, güncelleme, işler)
                                            │
                                            ▼
                                  crates/trust-core (tüm sistem işlemleri)
                                            │  yönetici gerekiyorsa
                                            ▼
                     trust-pc-manager.exe --elevated (UAC, tek işlem, named pipe)
```

- **trust-core** Tauri'yi bilmez; tek başına test edilir.
- **src-tauri** komutları ince tutar: iş parçacığı, ilerleme olayı, iptal.
- **src** sistemde hiçbir şeyi kendisi değiştirmez; yalnızca kimlik ve seçim gönderir.

## Modüller

| Modül | Görev |
|---|---|
| `safety` | Yasaklı yollar, junction ve bulut dosyası denetimi. Her silmeden hemen önce çalışır |
| `cleaner` | `rules/cleaner.toml` kurallarıyla tarama ve temizlik |
| `scan` | Tek tıkla tarama: bulgular ve sağlık puanı |
| `startup`, `services` | Başlangıç kayıtları ve servisler |
| `monitor` | CPU, RAM, GPU (PDH + DXGI), disk, ağ, işlemler |
| `apps`, `leftovers` | Kaldırma ve kalıntılar |
| `disk`, `dupes`, `dev` | Alan analizi, yinelenenler, proje çıktıları |
| `privacy`, `gaming` | Geri alınabilir gizlilik ayarları ve Windows tercihleri (`PREFERENCES`, tarama puanına girmez), profiller |
| `catalog` | Kurulabilen programların sabit listesi. Arayüz yalnızca bu listeden bir kimlik gönderebilir |
| `booster`, `background`, `tuning`, `changes`, `library` | Oyun güçlendirici: algılama, arka planı kısma, değişiklik defteri. Ayrıntı: [GAME_BOOSTER_PLAN.md](../GAME_BOOSTER_PLAN.md) |
| `frames`, `sensors`, `sessions`, `advice`, `hud` | FPS sayımı (ETW, oyuna girmeden), donanım değerleri, oturumlar, karşılaştırma, öneriler, gösterge |
| `display`, `audio`, `network` | Oyun başına ekran ve ses, bağlantı ölçümü |
| `screenshot` | Ekranları yakalama, PNG, pano, kaydetme ve Windows'un çevrimdışı metin okuması. Seçim ekranı ayrı bir sayfa: `shot.html`, `src/shot`. Her monitöre bir pencere açılır, çizim resmin kendi pikselinde yapılır |
| `picker`, `colors` | Renk seçici. İmlecin yanındaki kart ve büyüteç WebView değil, doğrudan çizilen pencerelerdir. Fare yalnızca seçim sürerken dinlenir, tuşlar `RegisterHotKey` ile alınır. Biçimler, formüller ve renk adları PowerToys ile aynı. Düzenleyici ayrı bir sayfa: `colors.html`, `src/colors` |
| `passwords`, `hotkeys`, `typing` | Kısayolla şifre yazma: DPAPI ile şifreli dosya, `RegisterHotKey`, `SendInput`. Klavye kancası yok |
| `repair`, `winget`, `schedule` | DISM/SFC/CHKDSK, güncellemeler, Görev Zamanlayıcı |
| `journal`, `recycle` | İşlem geçmişi ve geri alma |
| `elevate` | Yetkili yardımcı işlem |

## Yetki modeli

Uygulama normal kullanıcı olarak açılır. Yönetici gerektiren bir işlem istendiğinde aynı exe, `--elevated` ile
tek o işlem için başlatılır. İstek serbest komut değil, sabit bir işlem listesinden (`ElevatedOp`) biridir ve
yardımcı işlem her parametreyi yeniden doğrular. Sonuç named pipe ile döner, pipe'a bağlanan sürecin kimliği denetlenir.

Oyun sırasında kare saymak için yardımcı, oyun bitene kadar açık kalabilir. Kullanıcı bunun yerine hesabını bir kez
"Performans Günlüğü Kullanıcıları" grubuna ekletebilir; o zaman yönetici hakkı gerekmez.

Kurulum tüm kullanıcılar için yapılır (Program Files), çünkü yönetici olarak başlatılan exe'yi normal bir program
değiştirememeli. Kaldırıcı, `--cleanup` ile zamanlanmış görevi, başlangıç kaydını ve etkin profili geri alır.
Güncelleme paketi minisign ile imzalıdır; imzası tutmayan paket kurulmaz.

## Güvenlik ilkeleri

1. Tara → önizle → onayla → uygula. Tarama hiçbir şeyi değiştirmez.
2. Önbellekler kalıcı silinir (yeniden oluşurlar). Kullanıcının seçtiği dosyalar ve kalıntılar Geri Dönüşüm Kutusu'na gider.
3. Ayar değişikliklerinde önceki değer saklanır; geri alma bu değeri yazar, "varsayılan"ı değil.
4. Registry temizliği, RAM boşaltma, Defender/güvenlik duvarı/UAC/Windows Update kapatma yok.
5. Ağ erişimi yalnızca güncelleme denetimi (GitHub), winget ve kullanıcının başlattığı bağlantı testidir (ping, varsayılan 1.1.1.1). Telemetri yok.

## Aşamalar

1. Çekirdek: güvenlik, temizlik, günlük, geri alma
2. Çekirdek: izleme, başlangıç, servis, uygulama, disk, gizlilik, oyun, onarım, winget, zamanlama
3. Yetkili yardımcı ve Tauri kabuğu
4. Arayüz: Kolay mod, Uzman modu, TR/EN, açık/koyu tema
5. Gerçek sistemde deneme, NSIS kurulum dosyası, imzalı güncelleme, GitHub Actions
