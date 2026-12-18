// Gera tests/fixtures/whatsmeow_content.tsv com o Protobuf do whatsmeow.
// Copiar para a raiz do whatsmeow e rodar:
// FERRUX_OUT=<arquivo> go test -run TestFerruxContentVectors .
package whatsmeow

// Gerador de vetores do Ferrux: conteúdo de mensagens montado como em send.go.

import (
	"encoding/hex"
	"fmt"
	"os"
	"testing"

	"go.mau.fi/whatsmeow/proto/waCommon"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"google.golang.org/protobuf/proto"
)

func TestFerruxContentVectors(t *testing.T) {
	chat := types.NewJID("5511900000002", types.DefaultUserServer)
	cli := &Client{}
	key := func(fromMe bool) *waCommon.MessageKey {
		return &waCommon.MessageKey{RemoteJID: proto.String(chat.String()), FromMe: proto.Bool(fromMe), ID: proto.String("3EB0ALVO")}
	}
	// Mesma forma de BuildEdit, com horário fixo.
	edit := &waE2E.Message{EditedMessage: &waE2E.FutureProofMessage{Message: &waE2E.Message{ProtocolMessage: &waE2E.ProtocolMessage{
		Key: key(true), Type: waE2E.ProtocolMessage_MESSAGE_EDIT.Enum(),
		EditedMessage: &waE2E.Message{Conversation: proto.String("texto novo")}, TimestampMS: proto.Int64(1800000000000),
	}}}}
	revoke := cli.BuildRevoke(chat, types.EmptyJID, "3EB0ALVO")
	adminRevoke := &waE2E.Message{ProtocolMessage: &waE2E.ProtocolMessage{Type: waE2E.ProtocolMessage_REVOKE.Enum(), Key: key(false)}}
	forwarded := &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String("encaminhada"), ContextInfo: &waE2E.ContextInfo{
		ForwardingScore: proto.Uint32(3), IsForwarded: proto.Bool(true), Expiration: proto.Uint32(86400),
	}}}
	contact := &waE2E.Message{ContactMessage: &waE2E.ContactMessage{DisplayName: proto.String("Fulano"), Vcard: proto.String("BEGIN:VCARD\nVERSION:3.0\nFN:Fulano\nEND:VCARD")}}
	location := &waE2E.Message{LocationMessage: &waE2E.LocationMessage{DegreesLatitude: proto.Float64(-23.5505), DegreesLongitude: proto.Float64(-46.6333), Name: proto.String("Praça"), Address: proto.String("Centro")}}
	live := &waE2E.Message{LiveLocationMessage: &waE2E.LiveLocationMessage{DegreesLatitude: proto.Float64(-22.9068), DegreesLongitude: proto.Float64(-43.1729), Caption: proto.String("a caminho"), SequenceNumber: proto.Int64(7)}}
	ephemeral := &waE2E.Message{EphemeralMessage: &waE2E.FutureProofMessage{Message: &waE2E.Message{Conversation: proto.String("some")}}}

	out := ""
	for _, v := range []struct {
		name string
		msg  *waE2E.Message
	}{{"edit", edit}, {"revoke", revoke}, {"admin_revoke", adminRevoke}, {"forwarded", forwarded}, {"contact", contact}, {"location", location}, {"live_location", live}, {"ephemeral", ephemeral}} {
		b, err := proto.MarshalOptions{Deterministic: true}.Marshal(v.msg)
		if err != nil {
			t.Fatal(err)
		}
		out += fmt.Sprintf("%s\t%s\t%s\n", v.name, hex.EncodeToString(b), getEditAttribute(v.msg))
	}
	if err := os.WriteFile(os.Getenv("FERRUX_OUT"), []byte(out), 0o644); err != nil {
		t.Fatal(err)
	}
}
