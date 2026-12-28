# Oyun Güçlendirici: mimari ve plan

Önceki adım: [GAME_BOOSTER_RESEARCH.md](GAME_BOOSTER_RESEARCH.md). Genel mimari: [docs/MIMARI.md](docs/MIMARI.md).

## Parçalar

```
src/pages/gaming/*          arayüz: dokuz bölüm (Kolay modda beş)
src-tauri/src/automation.rs tek iş parçacığı; motorun sahibi, mesaj kuyruğu
src-tauri/src/booster.rs    ince komutlar
trust-core
  booster    motor: oyun algılama, saniyelik adım, karşılaştırma
  gaming     profil başlat / bitir, önizleme, bekçi süreç
  changes    değişiklik defteri: önce yaz, sonra uygula, yalnızca değer hâlâ bizimse geri al
  background hangi program kısılır, hangisi korunur
  tuning     süreç başına öncelik, EcoQoS, bellek, disk, çekirdek, duraklatma
  library    Steam, Epic, GOG, EA, Ubisoft, Battle.net, Riot, Xbox, elle eklenen
  frames     ETW ile kare ve ağ sayımı        sensors  CPU, GPU, VRAM, sıcaklık, saat hızı
  sessions   istatistik, arşiv, karşılaştırma  advice   kural tabanlı öneriler
  display, audio, network, hud
```

## Güvenlik kuralları

1. Kayıt, değişiklikten **önce** diske yazılır. Yazılamazsa değişiklik yapılmaz.
2. Geri almadan önce değer okunur. Artık bizim yazdığımız değer değilse kullanıcının seçimidir ve ona dokunulmaz.
3. Süreçler PID ve oluşturulma zamanıyla tanınır; numarası yeniden kullanılmış bir sürece işlem yapılmaz.
4. Geri alınamayan değişikliğin kaydı silinmez, arayüzde "Hepsini geri al" ile yeniden denenir.
5. Güçlendirme uygulamayla birlikte biter. Üç yol: normal çıkış, uygulamayı izleyen bekçi süreç, bir sonraki açılış.
6. Yönetici hakkı yalnızca kare sayımı ve gruba ekleme için, sabit işlem listesinden istenir.

## Birden çok oyun

En eski çalışan oyunun ayarları geçerlidir. O bitince ayarlar sıradaki oyuna devredilir; sonuncusu bitince her şey geri alınır.
Elle seçilmiş bir profili otomasyon değiştirmez.

## Karşılaştırma

Güçlendirme kapalı ve açık ölçümler sırayla yapılır, böylece ısınma ve sahne farkı iki tarafa da dağılır. Fark, aynı koşuldaki
turların kendi arasındaki oynamadan büyük değilse "ölçülebilir fark yok" denir. Yararsız çıkan oyunda güçlendirmeyi kapatma önerilir.
FPS bütün turlarda ekran hızının hemen altında sabitse bu öneri verilmez, sınırı kapatıp yeniden ölçmek söylenir.

## Aşamalar

| Aşama | Durum |
|---|---|
| Kurtarma: defter, bekçi, dış değişikliği algılama | Tamam |
| Kaynak yönetimi | Tamam |
| Oyun bulma ve oyun başına profil | Tamam |
| Ölçüm, oturumlar, karşılaştırma, öneriler | Tamam; sayım gerçek oyunda çalıştı |
| Ekran, ses, ağ | Tamam; gerçek ekran/ses değişimi henüz denenmedi |
| Arayüz | Tamam |

## Doğrulama (27 Aralık 2026, Ryzen 7 9800X3D, RTX 5070 Ti, Windows 11 26300)

| Sınama | Sonuç |
|---|---|
| Uygulama zorla kapatıldı (`Stop-Process -Force`) | Bekçi bildirim ayarını 120 ms içinde geri aldı ve kapandı |
| Hem uygulama hem bekçi öldü | Bir sonraki açılış ayarı geri aldı |
| Bütün çekirdeği yoran bir program | Yaklaşık 10 saniyede kısıldı, bitişte eski önceliğine döndü |
| Gizli, oyun açık, güçlendirme kapalı | Uygulama %0,00–0,01, pencere motoru %0,00–0,01 işlemci |
| Gizli, güçlendirme açık | Uygulama yaklaşık %0,10 işlemci, 90 MB |
| Canlı ölçüm sayfası açık, güçlendirme açık | Toplam yaklaşık %0,08 işlemci (kare sayımı kapalıyken) |
| Yetkili yardımcı, Path of Exile 2 (28 Aralık) | Onaydan sonra sayım başladı: 144–146 FPS, en yavaş %1 yaklaşık 118 |
| Karşılaştırma, Path of Exile 2, 2 × 20 sn, Dengeli profil | Fark yok: iki tarafta da 157 FPS. Oyun 160 Hz ekranın altında bir sınıra takılıydı, bu yüzden güçlendirmenin yararı hakkında karar vermez |
| Aynı oyun, sınır kapalı, 3 × 60 sn | Ölçülebilir fark yok: 161,9 → 162,6 FPS (turlar arası oynama ±%1,4). Ekran kartı %97 dolu, diğer programlar işlemcinin yaklaşık %2'sini kullanıyordu |
| Kare sayımı açık, güçlendirme kapalı (50 sn) | Uygulama %0,025, yardımcı %0,002 işlemci (pencere motoru hariç) |

Diğer yük ölçümleri 10–15 saniyelik örneklerdir.

**Henüz denenmeyenler:** kalıcı sayım izni (gruba ekleme), sayımın oyuna etkisi, gerçek ekran modu / HDR /
ana ekran / ses değişimi, oyun üstü gösterge, arka planın yoğun olduğu bir karşılaştırma, pilli bilgisayar, AMD/Intel ekran kartı, iki tür çekirdekli işlemci.

## Bilinen sınırlar

- Yalnızca üretilen kareler sayılır. DLSS/FSR'nin ürettiği kareler de sayıya girebilir.
- Vulkan ve OpenGL oyunlarında sayım Windows'un grafik çekirdeğinden yapılır.
- İşlemci sıcaklığı yoktur. Saat hızı, sıcaklık ve güç sınırı ekran kartında yalnızca NVIDIA'da okunur; okunamayan değer "–" görünür.
- Neyin sınırladığı bir tahmindir ve arayüzde öyle etiketlenir.
- İki modlu monitörlerde geçiş monitörün menüsündedir; yalnızca Windows'a bildirilen modlar seçilebilir.
- Varsayılan ses aygıtını değiştirmek için Windows'un belgelenmiş bir arayüzü yoktur; kendi ses sayfasının kullandığı arayüz çağrılır, sonuç okunarak doğrulanır.
- Program duraklatma Windows'un belgelenmemiş `NtSuspendProcess` çağrısını kullanır, varsayılan olarak kapalıdır. Klavye kancası olan bir programı duraklatmak tuş gecikmesine yol açabilir.
- İndirmeler hız olarak sınırlanmaz, indiren program duraklatılabilir.
- Gösterge özel tam ekranda görünmez.
