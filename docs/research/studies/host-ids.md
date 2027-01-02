# Linux VST3 class inventory

All 34 exports reported separate processor and controller IDs. Each matched its manifest and remained stable across 44.1, 48 and 96 kHz. The 68 IDs are distinct. All 102 rate runs completed without an error in the host report.

The host reads both IDs from the Linux VST3 factory. The check uses the stable ID derivation from the exported Manifold project identifier and the class role. Values below are the raw Linux IDs. This table covers the exact builds probed and makes no claim about platform-specific identifier formatting or GUI support.

| Export | Manifest ID | Processor | Controller |
|---|---|---|---|
| Arcflash | `arts.shamanic.manifold.arcflash` | `682deddf9422d85538499f027f18ffaa` | `4a5e4a7d233cc621a79d2aa036be572f` |
| Belfry | `arts.shamanic.manifold.sa-belfry` | `731cddb255a1447fc59ba609c467e30b` | `ff1665067f1daa8ea4c49687413cc134` |
| Bridle | `arts.shamanic.manifold.sa-bridle` | `dac5f92e7db662e1d7c9c99fc2ef78ad` | `95291956faaacd4f8619e70984c6810d` |
| Calamus | `arts.shamanic.manifold.sa-calamus` | `891e98e711a743fdff2a59db8f72eaa2` | `d1cd290a2b437c4c14cf1f9735b5e343` |
| Causeway | `arts.shamanic.manifold.sa-causeway` | `2825b3400b38e66253d886382031c675` | `c7212088709c73735ded5f594256a115` |
| Cirrus | `arts.shamanic.manifold.sa-cirrus` | `44ef27f9a6203865d1336acce7a4ecf5` | `c4b95e98ffab6e38c29c94c2cc70029b` |
| Dovetail | `arts.shamanic.manifold.sa-dovetail` | `65981e0aecbff5855b93380da4a009f9` | `e61d6b012a78d8b4e583ace1f8d7986e` |
| Driftwood | `arts.shamanic.manifold.driftwood` | `08472b151c34d2b92d9bd0d592e8c118` | `7ee51f765d6ae08f34c78df2b4d31f8b` |
| Escapement | `arts.shamanic.manifold.sa-escapement` | `5a8fe6563d25c1167d30946a9e8047d5` | `5843ce0bcf5f60ab95248a14532ce33b` |
| Filament | `arts.shamanic.manifold.sa-filament` | `3b9b3618a7f1e67de9e750e68e924032` | `4c8f37e0d52234e24623b42c91c5840e` |
| Flywheel | `arts.shamanic.manifold.sa-flywheel` | `65c28e22adfa4d120d14a5ef1871169b` | `78023be25a50949e43670fc972b32cdf` |
| Fossil | `arts.shamanic.manifold.sa-fossil` | `3d3a791809a81765e5962a6d3d72a580` | `be41cd36bb1b679db9ec10347b43d27d` |
| Hidebound | `arts.shamanic.manifold.sa-hidebound` | `854a9c578572e01166120e7d4ee06af9` | `f0bb6a0910a10b063b6a7ccd043a233a` |
| Keel | `arts.shamanic.manifold.sa-keel` | `4725a701aa81d56defbe03e7b1a35acd` | `0da8a68749b196245267229bcf9076f7` |
| Kiln | `arts.shamanic.manifold.sa-kiln` | `e4c48b358faa4c7accf3ff20c15f2a91` | `45af44ab70ae3554a77a54b230901f3f` |
| Lacuna | `arts.shamanic.manifold.sa-lacuna` | `912a539b25ea498ba01159cec322b369` | `6b94e51ae87120d5613c9eee2ce33d28` |
| Lilt | `arts.shamanic.manifold.sa-lilt` | `81f096339f874af550040b83f6aca1d7` | `b4a17c3e0b2f34b2cc716411e14446e8` |
| Palisade | `arts.shamanic.manifold.sa-palisade` | `912e36334e62bcce0af14d7e6f0e1321` | `c05769efff97adfbebabacbe7b1c1eb5` |
| Parallax | `arts.shamanic.manifold.sa-parallax` | `830e8ca028ce97a9bc49c5476713d970` | `77110911eb5f5ef7ec7064d9b7f107b0` |
| Prism | `arts.shamanic.manifold.sa-prism` | `77f90c2d21bc6ac302f7278a2c41af3d` | `85e78e68bce6dc75cbaa40d2039d44ee` |
| Quill | `arts.shamanic.manifold.sa-quill` | `59e7b480c9c023cfd20e0f7902829857` | `d2b27200eb05b57715f96aecf8af04a7` |
| Reedglass | `arts.shamanic.manifold.reedglass` | `f0acf964095883b3a917ec297e0b0455` | `a24f17213bbd632290e34e48facd8a81` |
| Relay | `arts.shamanic.manifold.sa-relay` | `abb023b9e2ca41cec4a5622769370cc5` | `e624448d5832f0f7be3dfe3e10b1d3a7` |
| Rookery | `arts.shamanic.manifold.sa-rookery` | `c50b8593dc904de4189883b1a6577d97` | `29f719a765f1abc242599e8df7bdc6fb` |
| Soundboard | `arts.shamanic.manifold.sa-soundboard` | `f5270c027ca9f089560cf6c3d655c2f9` | `60d243d76be9451a99fb285d1f67b6da` |
| Spindle | `arts.shamanic.manifold.sa-spindle` | `b6ce0324b3401ba1b4bbf527b3e08c51` | `c1e90ac43131131ddd6f84c4b041ef40` |
| Starling | `arts.shamanic.manifold.sa-starling` | `46494b1e496f34dbf4771a72fd597a80` | `a19a66a0035977b00470d830601d9ff8` |
| Syrinx | `arts.shamanic.manifold.sa-syrinx` | `34e8216066841139d7eba1bf4c4a16b7` | `0367a923f989d7fa35a3bf4f70d20db1` |
| Ternion | `arts.shamanic.manifold.ternion` | `44d6a32a75627f57b2c216005a10201b` | `f76473706616afdb33c38461aa2f4b69` |
| Tessera | `arts.shamanic.manifold.sa-tessera` | `48eb69d07c4b2713fdeff999711d0473` | `3a19b8c31549ff1f7800a8e6edc3e299` |
| Turnstile | `arts.shamanic.manifold.turnstile` | `b0666d009838f41dd40350d76cc9412d` | `5e7c8b673e6706187b647471423358b0` |
| Umbra | `arts.shamanic.manifold.sa-umbra` | `0156bc39c14325327bee040ebf588eb9` | `4e59510fd738d526653c11275faa815a` |
| Undertow | `arts.shamanic.manifold.sa-undertow` | `35d632199ccfd2db8f4a7dc9b6547527` | `2f359e1b9bdbdf5e88f65e456bc75234` |
| Weft | `arts.shamanic.manifold.sa-weft` | `b630a32777a52819b7212d9b26e710bc` | `3eee97da6d8c70d6bf9e75a2ed008139` |
