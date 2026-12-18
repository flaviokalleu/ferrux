// Gera tests/fixtures/whatsmeow_media.tsv: cifra de mídia como em Upload
// (getMediaKeys, cbcutil.Encrypt, HMAC truncado). Copiar para a raiz do
// whatsmeow e rodar: FERRUX_OUT=<arquivo> go test -run TestFerruxMedia .
package whatsmeow

import (
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"testing"

	"go.mau.fi/whatsmeow/util/cbcutil"
)

func TestFerruxMedia(t *testing.T) {
	mediaKey := make([]byte, 32)
	for i := range mediaKey {
		mediaKey[i] = byte(i * 7)
	}
	plaintext := []byte("conteúdo sintético de mídia do Ferrux, com mais de um bloco AES")
	out := ""
	for _, kind := range []MediaType{MediaImage, MediaVideo, MediaAudio, MediaDocument, MediaHistory, MediaAppState, MediaStickerPack, MediaLinkThumbnail} {
		iv, cipherKey, macKey, _ := getMediaKeys(mediaKey, kind)
		ciphertext, err := cbcutil.Encrypt(cipherKey, iv, plaintext)
		if err != nil {
			t.Fatal(err)
		}
		h := hmac.New(sha256.New, macKey)
		h.Write(iv)
		h.Write(ciphertext)
		data := append(ciphertext, h.Sum(nil)[:10]...)
		encHash := sha256.Sum256(data)
		plainHash := sha256.Sum256(plaintext)
		out += fmt.Sprintf("%s\t%s\t%s\t%s\n", kind, hex.EncodeToString(data), hex.EncodeToString(encHash[:]), hex.EncodeToString(plainHash[:]))
	}
	out = "#media_key\t" + hex.EncodeToString(mediaKey) + "\n#plaintext\t" + hex.EncodeToString(plaintext) + "\n" + out
	if err := os.WriteFile(os.Getenv("FERRUX_OUT"), []byte(out), 0o644); err != nil {
		t.Fatal(err)
	}
}
