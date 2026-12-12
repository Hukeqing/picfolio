import { useEffect, useMemo, useState } from 'react'
import type { TagTreeNode } from '../types'
import { findTagPath, pathToTagParentId } from '../utils'

type UseTagWorkspaceArgs = {
  activeKey: string
  pathname: string
  tagTree: TagTreeNode[]
  onNavigate: (path: string) => void
}

export const useTagWorkspace = ({ activeKey, pathname, tagTree, onNavigate }: UseTagWorkspaceArgs) => {
  const [searchKeyword, setSearchKeyword] = useState('')
  const parentId = pathToTagParentId(pathname)
  const levelPath = useMemo(
    () => parentId === null ? [] : findTagPath(tagTree, parentId),
    [parentId, tagTree]
  )

  useEffect(() => {
    if (activeKey === 'tags') setSearchKeyword('')
  }, [activeKey, pathname])

  const browseTag = (id: number | null) => {
    setSearchKeyword('')
    onNavigate(id === null ? '/tags' : `/tags/${id}`)
  }

  return {
    levelPath,
    missingLevel: parentId !== null && levelPath.length === 0,
    browseTag,
    searchKeyword,
    setSearchKeyword
  }
}
