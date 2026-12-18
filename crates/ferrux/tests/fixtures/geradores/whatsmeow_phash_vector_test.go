// Gera o phash de uma lista de dispositivos com participantListHashV2.
// Copiar para a raiz do whatsmeow e rodar: go test -run TestFerruxPhash -v .
package whatsmeow

import (
	"fmt"
	"testing"

	"go.mau.fi/whatsmeow/types"
)

func TestFerruxPhash(t *testing.T) {
	devices := []types.JID{
		types.NewADJID("5511900000002", 0, 0),
		types.NewADJID("5511900000002", 0, 3),
		types.NewADJID("5511900000003", 0, 0),
		types.NewADJID("123456", types.LIDDomain, 2),
		types.NewADJID("777", types.HostedDomain, 99),
	}
	fmt.Printf("PHASH\t%s\n", participantListHashV2(devices))
}
