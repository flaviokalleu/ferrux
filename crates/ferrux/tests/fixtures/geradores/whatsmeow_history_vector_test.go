// Gera tests/fixtures/whatsmeow_history.tsv: notificação de History Sync e
// bloco HistorySync comprimido com zlib e cifrado como mídia de histórico
// (getMediaKeys, cbcutil, HMAC truncado). Dados sintéticos.
// Copiar para a raiz do whatsmeow e rodar: FERRUX_OUT=<arq> go test -run TestFerruxHistory .
package whatsmeow

import (
	"bytes"
	"compress/zlib"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"testing"

	"go.mau.fi/whatsmeow/proto/waCommon"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/proto/waHistorySync"
	"go.mau.fi/whatsmeow/proto/waWeb"
	"go.mau.fi/whatsmeow/util/cbcutil"
	"google.golang.org/protobuf/proto"
)

func TestFerruxHistory(t *testing.T) {
	msg := func(id string, fromMe bool, ts uint64, m *waE2E.Message) *waHistorySync.HistorySyncMsg {
		return &waHistorySync.HistorySyncMsg{Message: &waWeb.WebMessageInfo{
			Key:              &waCommon.MessageKey{RemoteJID: proto.String("5511900000002@s.whatsapp.net"), FromMe: proto.Bool(fromMe), ID: proto.String(id)},
			Message:          m,
			MessageTimestamp: proto.Uint64(ts),
		}}
	}
	hist := &waHistorySync.HistorySync{
		SyncType:   waHistorySync.HistorySync_INITIAL_BOOTSTRAP.Enum(),
		ChunkOrder: proto.Uint32(1),
		Progress:   proto.Uint32(42),
		Conversations: []*waHistorySync.Conversation{{
			ID: proto.String("5511900000002@s.whatsapp.net"),
			Messages: []*waHistorySync.HistorySyncMsg{
				msg("3EB0H1", false, 1800000000, &waE2E.Message{Conversation: proto.String("oi do histórico")}),
				msg("3EB0H2", true, 1800000060, &waE2E.Message{ReactionMessage: &waE2E.ReactionMessage{
					Key: &waCommon.MessageKey{RemoteJID: proto.String("5511900000002@s.whatsapp.net"), FromMe: proto.Bool(false), ID: proto.String("3EB0H1")},
					Text: proto.String("👍"), SenderTimestampMS: proto.Int64(1800000060000)}}),
			},
		}, {ID: proto.String("120363000000000001@g.us")}},
		Pushnames: []*waHistorySync.Pushname{{ID: proto.String("5511900000002@s.whatsapp.net"), Pushname: proto.String("Fulano")}},
	}
	raw, err := proto.MarshalOptions{Deterministic: true}.Marshal(hist)
	if err != nil {
		t.Fatal(err)
	}
	var compressed bytes.Buffer
	w := zlib.NewWriter(&compressed)
	_, _ = w.Write(raw)
	_ = w.Close()
	mediaKey := bytes.Repeat([]byte{0x5A}, 32)
	iv, cipherKey, macKey, _ := getMediaKeys(mediaKey, MediaHistory)
	ciphertext, err := cbcutil.Encrypt(cipherKey, iv, compressed.Bytes())
	if err != nil {
		t.Fatal(err)
	}
	h := hmac.New(sha256.New, macKey)
	h.Write(iv)
	h.Write(ciphertext)
	data := append(ciphertext, h.Sum(nil)[:10]...)
	encHash := sha256.Sum256(data)
	plainHash := sha256.Sum256(compressed.Bytes())
	notification := &waE2E.Message{ProtocolMessage: &waE2E.ProtocolMessage{
		Type: waE2E.ProtocolMessage_HISTORY_SYNC_NOTIFICATION.Enum(),
		HistorySyncNotification: &waE2E.HistorySyncNotification{
			FileSHA256: plainHash[:], FileLength: proto.Uint64(uint64(compressed.Len())), MediaKey: mediaKey,
			FileEncSHA256: encHash[:], DirectPath: proto.String("/v/t62.ferrux/sintetico"),
			SyncType: waE2E.HistorySyncType_INITIAL_BOOTSTRAP.Enum(), ChunkOrder: proto.Uint32(1), Progress: proto.Uint32(42),
		},
	}}
	nb, err := proto.MarshalOptions{Deterministic: true}.Marshal(notification)
	if err != nil {
		t.Fatal(err)
	}
	out := fmt.Sprintf("notification\t%s\nblob\t%s\n", hex.EncodeToString(nb), hex.EncodeToString(data))
	if err := os.WriteFile(os.Getenv("FERRUX_OUT"), []byte(out), 0o644); err != nil {
		t.Fatal(err)
	}
}
