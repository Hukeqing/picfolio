import { useCallback, useState, type ChangeEvent } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { CurrentUser } from '../../../App'

type Params = {
  currentUser: CurrentUser | null | undefined
  onNavigate: (path: string) => void
  loadItems: (page: number, append: boolean) => Promise<void>
}

export const usePictureUpload = ({ currentUser, onNavigate, loadItems }: Params) => {
  const [isUploadingImage, setIsUploadingImage] = useState(false)

  const handleUploadImage = useCallback(async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.target
    const file = input.files?.[0]
    if (!file) return
    if (!file.type || !file.type.startsWith('image/')) {
      toast('只支持图片文件。', { type: 'error' })
      input.value = ''
      return
    }
    if (!currentUser) {
      input.value = ''
      onNavigate('/login')
      return
    }

    setIsUploadingImage(true)
    try {
      const result = await request('/api/item', {
        method: 'POST',
        headers: { 'Content-Type': file.type },
        body: file,
        onUnauthorized: () => onNavigate('/login'),
        expect: 'none'
      })
      if (!result) return
      toast('上传成功。', { type: 'success' })
      await loadItems(1, false)
    } finally {
      setIsUploadingImage(false)
      input.value = ''
    }
  }, [currentUser, loadItems, onNavigate])

  return { isUploadingImage, handleUploadImage }
}
